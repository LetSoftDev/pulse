# 0020. Unsubscribing from newsletters

Status: accepted, 2026-12-25.

## Context

A newsletter says how to leave it in its `List-Unsubscribe` header (RFC
2369), and most large senders take one `POST` without a page (RFC 8058).
Using it means contacting a host that the sender of a message chose. Until
now Pulse's own code contacted only the user's mail servers and sign-in
pages.

## Decision

- Two user actions come before the request: *Unsubscribe*, then an answer to
  a question that shows the host and names the message. *Unsubscribe* itself
  reads only headers, from the user's own mail server.
- **Nothing is stored.** The address carries a code that stands for the
  reader, so it is fetched each time, never kept in the database or logged
  (`UnsubscribeLink` redacts itself). Old mail works too, without a
  migration.
- `pulse-mime` splits the header and returns strings; `pulse-email`
  (`Unsubscriber`) decides what may be contacted: `https`, port 443, a named
  host with a dot (no IP address, `localhost`, `router`, `nas.local` or
  other local names), no login in the address. The host is shown in ASCII, so look-alike letters show.
- One `POST` with the body `List-Unsubscribe=One-Click`: no cookies, no
  referrer, no user agent, no redirects, certificate checked, 15 seconds. Any
  2xx is success. It is never repeated by itself.
- A page is only opened in the user's browser, on a click.
- A header that comes twice offers nothing.

A host name may still point to an address in the home network. The request
is sent only after that server has shown a trusted certificate for the name.
A router has none; a company's own server may, if the company installed its
certificate authority on this Mac. That is accepted: the request has a fixed
body and no login, and the user sees the host.

The subject and the chat's title are the sender's words in Pulse's question.
They are cut to 80 characters, lose the characters that turn text around, and
the host stands in a line of its own above the subject.

## Where Pulse leaves RFC 8058

- **DKIM is not checked.** The RFC wants a valid signature over both headers.
  Checking it needs a library and DNS requests, and the server's own
  `dkim=pass` proves nothing: a spammer's domain passes too. The question
  shows the host instead, and warns against answering unwanted mail.
- The body is `application/x-www-form-urlencoded` (allowed), not
  `multipart/form-data` (recommended).

## Consequences

- The sender learns that the address is read, when, and the user's IP
  address. The question says the first.
- Newsletters that offer only `mailto` are not covered; *Show original* helps
  to find a link in the text.
- An offer belongs to one newsletter, the chat to one address: the two may
  differ, so deleting the chat stays a separate question.
