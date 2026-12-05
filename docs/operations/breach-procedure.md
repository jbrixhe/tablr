# When personal data may have leaked

A personal data breach is any security problem that destroys, loses, changes, discloses or gives access to personal data: Guests' names, contact details and notes, Staff's accounts, the Audit Log, or the emails Tablr sends. It counts even if we only suspect it, even if it was an accident, and even if we fixed it quickly.

Each Restaurant is the **controller** of its Guests' data and the Agency is its **processor** (ADR 0003). That decides who does what:

- **The Agency** contains the breach, tells every affected Restaurant **without undue delay**, helps them, and records the breach.
- **Each affected Restaurant** decides whether to notify the Belgian Data Protection Authority (APD/GBA), **within 72 hours** of becoming aware, and whether to tell its Guests. The Agency drafts both for them.

Start the clock when anyone at the Agency first has a reasonable belief that a breach happened. Write that moment down.

## 1. Contain: in the first hour

Stop it getting worse, without destroying evidence. Before changing anything, take a snapshot of the database and copy the server's logs.

| What may be exposed     | What to do                                                                                                                                                                          |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Staff or Manager logins | Log everyone out: `DELETE FROM sessions;`. In Rauthy, revoke the sessions of the accounts involved and force new passwords.                                                         |
| A tablet                | Remove its access: Settings → Tablets → Remove access. To revoke every tablet at once: `UPDATE paired_devices SET revoked_at = now() WHERE revoked_at IS NULL;`.                    |
| Guests' Manage Links    | Make them useless: `UPDATE bookings SET manage_token_hash = NULL;`. Guests then call the Restaurant to change a Booking.                                                            |
| A server secret         | Rotate the leaked secret: the database passwords, `TABLR_RAUTHY_API_KEY`, the Brevo key in `TABLR_SMTP_URL`, `TABLR_TURNSTILE_SECRET`, or the deploy hook. Then restart the server. |
| The server itself       | Take it off the network. Then restore from a backup older than the breach onto a new server with new secrets.                                                                       |

## 2. Assess: before telling anyone

Answer these, and write the answers in the breach register (section 4):

1. **What happened?** When did it start, when did we notice, and how?
2. **Which Restaurants are affected?** Data is kept apart per Restaurant (ADR 0005), so check whether the breach crossed that line or stayed inside one Restaurant. Each Restaurant's Audit Log shows what its people and devices did.
3. **Which data, and how many people?** Guests, Staff, or both. Names only, or also emails, phone numbers and notes? Notes can hold health details such as allergies.
4. **What is the risk to those people?** Consider phishing using a real Booking, identity theft, embarrassment from notes, or nothing beyond the leak itself.

## 3. Tell: within 24 hours of becoming aware

- **Every affected Restaurant:** phone the Manager, then send an email they can forward. It should cover:
  - what happened;
  - which of their data is involved, and roughly how many Guests or Staff;
  - what we have done so far;
  - what we recommend.
- **The APD/GBA:** the Restaurant notifies through the authority's online form. We prepare the text, with the answers from section 2, so the Restaurant can file it well within 72 hours. If something isn't known yet, the Restaurant files what is known and completes it later.
- **The Guests:** only if the risk to them is high, for example notes with health details or contact details exposed in bulk. The Restaurant decides. Tablr can send the email in each Guest's language from the Restaurant's own address.

If a Restaurant cannot be reached, keep trying and write each attempt in the register.

## 4. Record: always, even for a near miss

The breach register is `docs/operations/breaches.md`. It is kept for the life of the service and contains no personal data. For each breach, record:

- the date it was noticed and the dates it started and ended;
- what happened and its cause;
- the data and Restaurants involved;
- the decision on notifying, and why;
- who was told, and when;
- what we changed so it can't happen again.

Then fix the cause, add a test or an alert that would have caught it, and review this page.
