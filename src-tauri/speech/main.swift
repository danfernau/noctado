// Turns speech into text with the model built into macOS 26. Nothing leaves the Mac.
//
//   noctado-speech check          prints "ok" if this Mac can do it
//   noctado-speech listen         microphone, until stdin closes
//   noctado-speech file <wav>     same path without a microphone, for tests
//
// Closing stdin ends the recording, so the microphone is also released when Noctado dies.
// stdout, one JSON object per line: {"text"} while speaking, then {"final"} or {"error"}.

import AVFoundation
import Foundation
import Speech

struct Failure: Error { let code: String }

func say(_ key: String, _ value: String) {
  let line = try! JSONEncoder().encode([key: value])
  FileHandle.standardOutput.write(line + Data([10]))
}

func locale() async -> Locale? {
  for id in Locale.preferredLanguages + ["de_DE"] {
    if let l = await SpeechTranscriber.supportedLocale(equivalentTo: Locale(identifier: id)) { return l }
  }
  return nil
}

func transcribe(file: String?) async throws {
  guard let locale = await locale() else { throw Failure(code: "unsupported") }
  // Not the progressive preset: its fast results get more words wrong.
  let transcriber = SpeechTranscriber(
    locale: locale, transcriptionOptions: [], reportingOptions: [.volatileResults], attributeOptions: [])
  if let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
    try await request.downloadAndInstall()
  }
  let analyzer = SpeechAnalyzer(modules: [transcriber])

  let reader = Task {
    var done = ""
    for try await result in transcriber.results {
      let part = String(result.text.characters)
      if result.isFinal { done += part }
      say("text", result.isFinal ? done : done + part)
    }
    return done
  }

  guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [transcriber])
  else { throw Failure(code: "unsupported") }
  let (audio, feed) = AsyncStream<AnalyzerInput>.makeStream()
  try await analyzer.start(inputSequence: audio)
  if let file {
    let wav = try AVAudioFile(forReading: URL(fileURLWithPath: file))
    let convert = try converter(from: wav.processingFormat, to: format)
    while wav.framePosition < wav.length,
      let buffer = AVAudioPCMBuffer(pcmFormat: wav.processingFormat, frameCapacity: 4096)
    {
      try wav.read(into: buffer)
      if let input = convert(buffer) { feed.yield(input) }
    }
  } else {
    guard await AVCaptureDevice.requestAccess(for: .audio) else { throw Failure(code: "denied") }
    try await record(as: format) { feed.yield($0) }
  }
  feed.finish()
  try await analyzer.finalizeAndFinishThroughEndOfInput()
  say("final", try await reader.value.trimmingCharacters(in: .whitespacesAndNewlines))
}

typealias Convert = (AVAudioPCMBuffer) -> AnalyzerInput?

/// Microphones deliver other sample rates than the model wants.
func converter(from: AVAudioFormat, to: AVAudioFormat) throws -> Convert {
  guard let converter = AVAudioConverter(from: from, to: to) else { throw Failure(code: "nomic") }
  converter.primeMethod = .none
  return { buffer in
    let frames = Double(buffer.frameLength) * to.sampleRate / from.sampleRate
    guard let out = AVAudioPCMBuffer(pcmFormat: to, frameCapacity: AVAudioFrameCount(frames) + 16)
    else { return nil }
    var given = false
    converter.convert(to: out, error: nil) { _, status in
      status.pointee = given ? .noDataNow : .haveData
      defer { given = true }
      return given ? nil : buffer
    }
    return out.frameLength > 0 ? AnalyzerInput(buffer: out) : nil
  }
}

/// Microphone, until stdin closes.
func record(as format: AVAudioFormat, feed: @escaping (AnalyzerInput) -> Void) async throws {
  let engine = AVAudioEngine()
  let input = engine.inputNode
  let from = input.outputFormat(forBus: 0)
  guard from.sampleRate > 0, from.channelCount > 0 else { throw Failure(code: "nomic") }
  let convert = try converter(from: from, to: format)
  input.installTap(onBus: 0, bufferSize: 4096, format: from) { buffer, _ in
    if let audio = convert(buffer) { feed(audio) }
  }
  try engine.start()
  say("text", "")
  await withCheckedContinuation { (stopped: CheckedContinuation<Void, Never>) in
    Thread.detachNewThread {
      while readLine() != nil {}
      stopped.resume()
    }
  }
  engine.stop()
  input.removeTap(onBus: 0)
}

let args = CommandLine.arguments.dropFirst()
switch args.first {
case "check":
  let ok = SpeechTranscriber.isAvailable
  let known = await locale() != nil
  print(ok && known ? "ok" : "no")
case "listen", "file":
  do {
    try await transcribe(file: args.first == "file" ? args.last : nil)
  } catch {
    say("error", (error as? Failure)?.code ?? error.localizedDescription)
    exit(1)
  }
default:
  exit(2)
}
