# Teams and Outlook

Apple Mail needs none of this. Teams, and Outlook without Apple Mail, need an application ID from Microsoft Entra, once per organisation. One ID serves both, but the logins are separate: Teams never gets access to mail and vice versa. Only work accounts can use Teams this way.

In the [Entra admin center](https://entra.microsoft.com) under App registrations:

1. **New registration**, supported account types: **multiple Entra ID tenants**. With "single tenant" the login fails.
2. **Authentication** → add a redirect URI → platform for mobile and desktop applications (not "Web"), URI `http://localhost`. Do not create a secret.
3. **API permissions**, Microsoft Graph, delegated: `User.Read`, `offline_access`, plus `Chat.Read` for Teams and `Mail.Read` for Outlook. Under Microsoft's default policy an admin has to **grant consent**.
4. Copy the **Application (client) ID** from the overview into Noctado. Not the directory ID.

Noctado reads one-to-one, group and meeting chats, no channels. The first time it goes back 24 hours, then it looks every two minutes.
