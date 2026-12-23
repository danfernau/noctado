// Runs inside osascript. Only reads; never starts Mail and never changes a message.
function run([command, arg]) {
  const mail = Application("Mail");
  if (!mail.running()) return "null";
  const inboxes = () => mail.inbox.mailboxes();
  const boxes = () => {
    let sent = [];
    try {
      sent = mail.sentMailbox.mailboxes();
    } catch {} // no account that keeps sent mail; the inbox still works
    return [...inboxes(), ...sent];
  };

  if (command === "name") {
    const names = mail.accounts().map((a) => a.fullName());
    return JSON.stringify(names.find((n) => n) || "");
  }

  if (command === "list") {
    const received = inboxes().length;
    const since = new Date(Number(arg) * 1000);
    const found = boxes().flatMap((box, i) =>
      box.messages
        .whose({ dateReceived: { _greaterThan: since } })
        .id()
        .map((id) => {
          try {
            return { box: i, id, message_id: box.messages.byId(id).messageId() || "", sent: i >= received };
          } catch {
            return null; // moved away in the meantime
          }
        }),
    );
    return JSON.stringify(found.filter((m) => m));
  }

  // read: one answer per message, in order. Stops early so Mail stays responsive.
  const all = boxes();
  const stop = Date.now() + 15000;
  const out = [];
  for (const ref of JSON.parse(arg)) {
    if (out.length > 0 && Date.now() > stop) break;
    try {
      const m = all[ref.box].messages.byId(ref.id);
      if ((m.messageId() || "") !== ref.message_id) throw new Error("other message");
      // The raw message: Mail's own `content` is slow and often empty in the background.
      // Text comes before attachments, so a cut only drops those.
      let source = "";
      try {
        source = (m.source() || "").slice(0, 2000000);
      } catch {} // not on this Mac yet
      out.push({ received: Math.floor(m.dateReceived().getTime() / 1000), source });
    } catch {
      out.push(null);
    }
  }
  return JSON.stringify(out);
}
