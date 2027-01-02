# Mockeca: specification

Items marked **(proposal)** are sensible defaults that have not been confirmed: follow them, and raise a better option before building on top of it.

## 1. Product

A mobile developer runs an app on a phone, simulator or emulator. Mockeca sits between the app and the server and lets them:

1. **Inspect** every request and response.
2. **Mock** a response, starting from the one they are looking at.
3. **Stop** a request or a response at a breakpoint, edit it, and decide what goes on.

The point is that these three happen in the same window, on the same request. Going from "I see this response" to "next time return this edited version" takes one click.

It must feel light: fast launch, low memory, small download, simple native interface.

Mockeca runs on macOS 15 or later, on Apple Silicon. Its interface is in English.

## 2. Vocabulary

| Term | Meaning |
|---|---|
| Project | A folder `Name.mockeca` with JSON files. Holds hosts, endpoints, rules, scenarios. Meant for Git. |
| Endpoint | Method + path pattern saved in the project, optionally limited to one host. Holds recordings and mocks. |
| Recording | A real response captured from the server. Read only. Duplicate it to get an editable mock. |
| Mock | An editable response: status, headers, body (JSON or file), delay. Or a network failure. |
| Rule | "When this matches, do that" applied to the response already chosen, real or mocked. |
| Scenario | A named set of choices, one per endpoint, that switches many mocks at once. |
| Unmatched policy | What happens to a request with no mock selected. |
| Breakpoint | Where to stop: on the request, on the response, or both. |

**A breakpoint and a mock are independent.** The breakpoint says *where to stop*. The mock, scenario or policy says *who answers next*. An endpoint can have both.

## 3. What happens to a request

Follow this order exactly. Each step writes one line to the Log.

1. **Host policy** (Settings, Hosts): `read`, `pass through` (tunnel, never decrypted) or `block`. The rest applies only to `read`. A host that is not listed passes through: it appears in the traffic list with a button to start reading it.
   - A host comes from the open project, from Mockeca's default list or from the user. Changing or removing a host of the project writes `project.json`; the others are kept by the app, outside the project. **(proposal)**
2. **Find the endpoint** with host, method, path pattern and the endpoint's match mode (section 4).
3. **Request breakpoint**, if there is one and breakpoints are active. Wait for the user (section 6). A request that has a one-shot answer (4.1) is not stopped: it is already decided.
4. **Choose who answers.** The first level that has a choice for this endpoint wins:
   1. A one-shot answer picked in the breakpoint popup.
   2. The scenario of this device, if the device has its own.
   3. The active project scenario.
   4. The endpoint's own mode: fixed, sequence or random.
   5. The unmatched policy.
5. **Get the response**: call the server, or build the mock (evaluate dynamic values, load the file).
6. **Rules**: run the first enabled rule that matches, and only that one. It acts on the response from step 5, real or mocked.
7. **Response breakpoint**, if there is one. The user sees the response after the rule.
8. **Delay and device network profile**, then deliver to the app.

Details that are easy to get wrong:

- An endpoint has three distinct states: *no mock* (falls to the unmatched policy), *real server* (always goes to the server, even when the policy is "return error") and *a chosen mock*. Do not merge the first two.
- A rule whose action is "stop at breakpoint" and whose conditions only read request data stops at step 3, before the server is called.
- An answer picked or edited in the breakpoint popup is final. Rules do not touch it. **(proposal)**
- When "Mocks active" is off, mocks, scenarios, rules and the unmatched policy are all skipped and everything goes to the server. Breakpoints still work, including rules that stop at a breakpoint, because breakpoints have their own switch.
- A mock can be valid "always" or "only once". After one use, it returns to *no mock*.
- When capture is paused, traffic still flows straight to the server. It is not recorded, mocked or stopped.
- A mocked response carries the header `X-Mockeca: <mock name>`, and one that a rule changed carries the name of the rule. A real response that nothing changed never does. Percent-encode names that are not ASCII. **(proposal for the encoding)**
- In a scenario, an endpoint left alone means "real server". The scenario has its own row for the unmatched policy and one for rules: the project's own, none, or one specific rule.

### Unmatched policy

Lives in the sidebar, always visible: `pass` (default) sends it to the server, `error` returns a status (default 501, editable) with body `{"error":"no_mock","message":"No mock for this endpoint."}`, `drop` breaks the connection, `breakpoint` stops it and opens the popup.

## 4. Endpoints and responses

**Path pattern.** `:name` captures one segment, `*` matches anything. The query string is not part of the pattern. Matching covers the whole path. The most specific pattern should win over a wildcard. **(proposal: literal segment > `:name` > `*`, then project order)**

**Host.** Optional. An endpoint without one matches every host of the project.

**Match mode**, per endpoint: method and path; path and query parameters; path and a body field; GraphQL operation (`operationName` in `POST /graphql`, shown as its own endpoint).

**Response modes:**

- **Fixed**: always the selected one.
- **Sequence**: steps of "this response, N times". At the end: stay on the last step or restart from the first. Keep a "Restart sequence" way back to step 1. **(proposal)**
- **Random**: a percentage per response. If the sum is under 100, the rest goes to the real server. Over 100 is an error and cannot be saved.

Recordings are not part of the shared project. A recording used as the answer, in a sequence or in a random mode is saved as a masked mock. Only text is recorded, and at most 20 responses for each endpoint: the oldest go. **(proposal for the limit)**

**Mock types:** JSON, file (copied into the project folder, `Content-Type` from the file type), no connection (drop after the delay, no status or body), timeout (hold the connection and never answer).

**Delay:** none, 500 ms, 2 s, 10 s in the quick menus; a slider in "New response". A delay can belong to a mock or to the endpoint, so it also applies when the real server answers.

**Dynamic values** in a mock body or header, evaluated on every call:

| Token | Value |
|---|---|
| `{{now}}` | ISO 8601 date and time, UTC |
| `{{today}}` | ISO date |
| `{{uuid}}` | Random UUID |
| `{{number 1 100}}` | Integer in the range, inclusive |
| `{{name}}` | Person name |
| `{{path.id}}` | Path parameter |
| `{{query.page}}` | Query parameter |
| `{{body.order}}` | Field of the request body |
| `{{count}}` | Number of this call to the endpoint |

When a token is the entire JSON string, keep the type: `"{{number 1 100}}"` becomes `37`, not `"37"`. Inside a longer string it stays text.

**JSON editor** (used everywhere): format, compact, syntax colors on or off, line numbers, insert dynamic value, preview with the values filled in, inline error with the line. Formatting works on tokens, not on parsed objects, so `8.90` and very large integers stay exactly as typed.

## 5. Rules

First match wins, top to bottom. The user can reorder them. **(reordering is a proposal)**

A new rule is off until the user turns it on, so that nothing changes before they have said what it is for. A rule that a scenario names cannot be deleted. **(proposals)**

- **Scope:** method (or any) and path pattern.
- **Conditions:** response status, response body, request body, request header, query parameter, path parameter, cookie, call number.
- **Operators:** is, is not, contains, greater than, less than, exists, does not exist, matches regex. A numeric comparison on a missing value is false.
- **Joining:** each condition after the first joins with *and* or *or*. *And* binds tighter: `A and B or C` means `(A and B) or C`. No conditions means it always matches.
- **Actions**, in order, more than one allowed: set status, replace body, change a JSON field (dotted path such as `items.0.price`), wait N seconds, drop connection, stop at breakpoint.
- **Tester:** pick a captured request and see "matches" or the exact reason it does not ("the status is 404"), with the original response beside what the app would receive.

The reference algorithm is in `design/prototype/Rules.dc.html`, functions `glob`, `test`, `match` and `run`. Port the semantics, not the code. Use a regex engine with linear time (the Rust `regex` crate).

## 6. Breakpoints

**Ways to create one:** click the gutter on the left of a traffic row; the "Stop at" buttons in the inspector; the context menu; the endpoint page; a rule with the "stop at breakpoint" action (a conditional breakpoint); the unmatched policy.

**Marker:** a blue tag. Pointing right = request, pointing left = response, both = both.

**The popup** (740 × 580) opens over the main window, shows the path of the request (App, Request, who answers next, Response, App) and how long it has been held.

| Stopped at | The user can |
|---|---|
| Request | Edit method, path, headers and body, then continue. Turn on "also stop at the response". Answer now with a saved mock, without calling the server. Edit that mock before sending. Type a JSON from scratch. Abort. |
| Response | Edit status, headers and body, then deliver. Swap it for a saved mock. Abort. |

- A response typed at the popup is filled in like the body of a mock: its dynamic values (section 4) are those of the request that is held. An edited request goes as typed, and what was not edited goes byte for byte. The inspector then shows the headers and body that went on; the row keeps the method and path the app asked for, which are what the next call is matched by.
- Footer option: "remove this breakpoint" (do not stop here again), or "save as mock" while editing an answer.
- Several requests can wait at once. Show the oldest first, say how many are waiting, and offer "continue all". Holding one request must never block another.
- **The app decides the timeout, not Mockeca.** If the app closes the connection, the popup changes to "the app gave up", keeps what the user typed so it can be saved for the next try, lets the user pick the response of that next try, and explains how to raise the timeout: `timeoutIntervalForRequest` on iOS, `readTimeout` on OkHttp.
- If Mockeca is not in front, send a macOS notification and show the blue dot on the menu bar icon.

## 7. Main window

Reference: `design/screens/02-main-window.png`.

- **Toolbar:** pause capture, clear, breakpoints list, columns, connect device, device filter, scenario, "Mocks active", text filter.
- **Sidebar:** project switcher, Traffic, Live messages, Saved endpoints, Rules, Scenarios, Devices, Log, Settings. Then the unmatched policy and "Save everything that passes" (off by default).
- **Traffic table:** columns Time, Method, Path, Status, Duration, Answered by; optional Device, Host, Size, Type. The user shows, hides, reorders (drag), resizes and sorts them, and the choice is remembered. "Restore default" restores them. The newest request comes first; a click on a header sorts by that column, another the other way, a third goes back. Devices are told apart by the port they use: each Android emulator gets its own, and iOS simulators, which use the proxy of the Mac, show together.
- **Clicking a row** opens its details on the right. **Clicking the same row again** closes them. The panel is resizable.
- **Answered by** shows "Server", the mock name, or the rule name. Anything simulated is orange.
- **Inspector:** Repeat, Save to project, Create rule. A "Next time" box chooses who answers the next call, where to stop and the delay. Tabs: Request, Response, Timing, cURL, Mock. When a rule changed the response, the Response tab switches between "what the app received" and "what the server sent". Repeat sends the request again through the proxy, from this Mac, so it is listed, mocked and stopped like any other.
- **"Mock this response"** copies the visible response into a new mock, selects it for the endpoint and opens it for editing. With no project open, it asks for a folder first. The host is listed as `read` in `project.json`, so the mock also works without the app.
- **Context menu:** save request and response ⌘S, edit saved response ⌘E, mock this response ⌘M, stop at request ⌘B, stop at response, create rule from this one, repeat ⌘R, copy as cURL, remove from list ⌫.
- **Timing** phases: DNS, connect, TLS, send, wait, download. For a mock: Mockeca, delay. Time waiting at a breakpoint is its own phase, and a connection that was already open has no DNS, connect or TLS.

The table must stay smooth with 10,000 rows while traffic arrives.

## 8. Other screens

- **Live messages:** WebSocket and SSE, one message at a time, with direction. Hold messages from the server, edit, release or discard them. Send a new message to the app or to the server, once or every 1 s or 5 s. Drop and reopen the connection. SSE only goes to the app.
  - Only on the hosts that are read. Messages are kept in memory only, the last 1,000 of each connection. Servers are asked for no compression, so that each message can be read. `mockeca run` prints the direction and size of each message, never what it says. **(proposal)**
  - "Hold server messages" counts for every connection and is off when the app starts. What waits keeps its order: turning the hold off lets it all go, and a server that closes meanwhile does not overtake it. **(proposal)**
  - A dropped connection is cut with no goodbye, and it is the app that opens another, so there is no button to reopen. A device set to "No internet" loses its connections. **(proposal)**
  - An event of a stream is edited and written as its data; one written with its fields (`event:`, `id:`) goes as written. A message sent again and again stops with "Stop", or when its connection closes. **(proposal)**
- **Scenarios:** a table with endpoints as rows and scenarios as columns. Rename, duplicate, delete, copy the CLI command.
- **Devices:** each one can have its own scenario and network profile (Normal, 4G, 3G, Unstable, No internet). Shows whether HTTPS can be read and, if not, why and how to fix it. New devices need approval.
  - Network profiles, on the hosts Mockeca reads: 4G adds 60 ms and brings the answer at 9 Mbps; 3G adds 300 ms at 1.5 Mbps; Unstable adds 500 ms and loses 1 request in 5; No internet drops every connection, including those to hosts that pass through. A lost request never reaches the server. Uploads are not slowed. **(proposal)**
  - A device of the network is known by its address and one of this Mac by the port it uses, so the iOS simulators show together as "This Mac". What is chosen for a device (scenario, network, capture) holds until Mockeca quits; its name and approval are kept. **(proposal)**
  - "Capture from this device" off lets its traffic through unseen, as paused capture does. "Only project hosts" hides the hosts that are not listed, which pass through anyway; it is off until the user turns it on. **(proposal)**
- **Log:** what the proxy did to each request and why, step by step with times. Filter, search, export. Some errors have a fix button, for example "pass this host through" after certificate pinning is detected.
  - Kept in memory only, the last 10,000 lines. It has the path of each request and never its query, headers or bodies, so the exported file holds no secret of them. **(proposal)**
  - Besides requests, it says when the proxy starts, a device connects or asks to use it, a certificate is refused, a host is not read or is blocked, and the project cannot be read. A failure is an error; an app that gave up, a request with no mock answered by the policy and a broken project are warnings. **(proposal)**
  - A host that is not read also has a button to read it. **(proposal)**
- **Import:** HAR, Postman 2.1, OpenAPI, cURL. Preview the items; for endpoints that exist, choose merge, replace or create another. **Export:** Mockeca folder, HAR, OpenAPI, always masked.
  - The folder is a copy of the project, never written over a folder with something in it. No export is written inside the project. With mocks left out, endpoints keep only `real` or `none` and scenarios lose their mock choices. **(proposal)**
  - HAR is the recorded responses. An endpoint with no host takes the first one the project writes in full, or `localhost`. **(proposal)**
  - OpenAPI is 3.0.3 in JSON: an endpoint is an operation, and each mock or recording an example of its status. **(proposal)**
  - Secrets are hidden again on the way out: headers, JSON and form bodies and queries, and what an endpoint matches or a rule compares or writes under a hidden name. A file of a file mock is hidden when it is text, and goes as it is otherwise. **(proposal)**
  - Secrets are hidden as a file is read, before it is previewed or saved. Of a request, only method, host and path are kept. **(proposal)**
  - HAR: the requests of a method, host and path are one endpoint. A response of the same status and body is taken once, up to 20; one that is not text is left out. **(proposal)**
  - cURL: the command is an endpoint that answers 200 with nothing. **(proposal)**
  - Postman, collection 2.0 or 2.1: a request is an endpoint and each of its saved examples a response. Variables of the collection are filled into addresses and bodies; one with no value is a parameter of the path, or leaves the endpoint with no host. **(proposal)**
  - OpenAPI 3, in YAML or JSON: an operation is an endpoint on the first server, and each of its statuses a response: its examples, or a body made from its schema. `$ref` is followed within the file only. **(proposal)**
  - A new endpoint answers with its first response that is not an error. Merging adds what is new and keeps what answers; replacing takes the place of the responses there are; another endpoint of the same method and path answers only once its match is changed. A host the project says nothing of is read. **(proposal)**
- **Settings:** Proxy, Hosts, Security, Command line, Updates.
- **Menu bar:** switch mocks on or off, choose the scenario and the answer of recent endpoints without opening the window. "Send everything to the real server" turns off the scenario and the mocks, which skips mocks, scenarios, rules and the unmatched policy; nothing in the project changes. **(proposal)** Choosing an answer in the panel turns off the scenario that is on. A right click opens a menu to pause the capture and to quit.
- **First run:** install the certificate, allow local network devices, allow notifications. Each step can be skipped.
  - The certificate goes to the login keychain, trusted for this user only, and macOS asks for the password. It is removed in Keychain Access, as "Mockeca CA" and an identifier. **(proposal)**
  - macOS needs no local network permission for a proxy that only takes connections in. That step asks for what reaches servers of the network, and opens the proxy for a moment so that the firewall can ask. macOS does not say what was answered. **(proposal)**
  - The screen shows once. "Set Up This Mac…" in the app menu opens it again. **(proposal)**

## 9. Security and privacy

This tool decrypts traffic, so these are requirements, not extras.

- Generate a **unique CA on each Mac**. Never ship a shared one. The private key stays in the Keychain, never in the project, a log or an export. The command line can instead make a certificate for one run, whose key stays in memory and ends with it.
- Mask captured data before saving, copying or exporting. Default names: `authorization`, `cookie`, `set-cookie`, `x-api-key`, `password`, `access_token`, `refresh_token`, `id_token`, `client_secret`, the Brazilian field names `senha`, `cpf` and `cartao`, plus what the user adds. The default names are always hidden; the added ones are kept in the project. **(proposal)** Match header names and JSON keys at any depth, ignoring case. The value becomes `(hidden)`. Memory keeps the original so the request still works.
- A value the user types by hand into a mock is saved as typed. The editor warns when a mock still contains `(hidden)`.
- Only hosts that the user chose to read are decrypted. `*.apple.com` and `*.googleapis.com` are listed as pass through by default.
- Only approved devices may use the proxy (on by default). Requests from the Mac itself are always allowed. With this off, a new device is allowed and listed the first time it sends a request; one the user refused stays refused. **(proposal)**
- The user can export the certificate, and make another one in its place. That disconnects the devices, and each has to trust the new certificate. **(proposal)**
- The proxy listens on the Mac only. It also listens on the address of the Mac on the local network while the "Connect device" sheet is open, or while a device of that network is allowed, and only on a private address. **(proposal)**
- A new device is refused until the user allows it, with the capture paused too; only the certificate page `/cert`, which serves the public certificate and never the key, answers it. An approval is for the address of the device on one router. A device cannot reach through the proxy what listens on the Mac itself. **(proposal)**
- Unsaved traffic is deleted on quit by default. Limit of 10,000 requests in memory; the option also offers 1,000 and 50,000.
- Crash reports are off by default and never contain requests, responses or host names.

## 10. Architecture **(proposal)**

```
mockeca/
  crates/
    mockeca-core/     proxy, CA, matching, rules, breakpoints, project files
    mockeca-ffi/      UniFFI layer for Swift
    mockeca-cli/      the `mockeca` command
  apps/macos/         SwiftUI app, Xcode project, XCFramework from mockeca-ffi
  fixtures/           sample project and recorded traffic for tests
```

- **Proxy:** `hudsucker`, on `tokio`, `hyper`, `rustls` and `rcgen`. Why, what was checked and what is ours to write: [decision 0001](decisions/0001-proxy.md).
- **State lives in Rust.** Swift sends commands and receives events. Batch traffic events (about every 250 ms) so a burst does not flood the main thread, and let the table hold new rows for up to two seconds while the user scrolls it. Fetch bodies only when a row is opened.
- **Breakpoints:** each held request waits on its own one-shot channel. Also watch the client connection, to detect that the app gave up.
- **Bodies:** keep the original bytes. Decompress gzip, br and zstd only to display. If the user edits, send it uncompressed and correct `Content-Length` and `Content-Encoding`.
- **Large bodies:** stream them. Keep up to 10 MB of each body in memory for display, and 256 MB of bodies in all: past that, the oldest are let go. What is captured is not written to disk, so nothing is spilled to a temporary file.
- **UI:** SwiftUI, `@Observable` state. Try SwiftUI `Table` with column customization first; move to `NSTableView` if it fails the 10,000 row target. The code editor should be an `NSTextView` wrapper.
- **Distribution:** Developer ID and notarization, outside the Mac App Store, downloaded from GitHub releases. The sandbox gets in the way of changing the system proxy and of calling `simctl` and `adb`.

## 11. Project folder **(proposal)**

```
CornerMarket.mockeca/
  project.json
  endpoints/get-v1-orders.json
  rules.json
  scenarios.json
  files/receipt-1042.pdf
  .local/                    recordings and per-user state, in .gitignore
```

Every key of every file is listed in [PROJECT-FORMAT.md](PROJECT-FORMAT.md).

One file per endpoint, stable key order, two-space indent, final newline: this keeps Git diffs small. Every file has `"version": 1`. Watch the folder and reload when it changes outside the app. Write to a temporary file and rename, so a crash never leaves half a file.

```json
{
  "version": 1,
  "method": "GET",
  "host": "api.cornermarket.example",
  "path": "/v1/orders/:id",
  "match": { "by": "path" },
  "respond": { "mode": "fixed", "use": "on-the-way", "delayMs": 0 },
  "breakpoint": { "request": false, "response": false },
  "mocks": [
    {
      "id": "on-the-way",
      "name": "On the way",
      "status": 200,
      "delayMs": 0,
      "headers": [["Content-Type", "application/json; charset=utf-8"]],
      "body": { "type": "text", "text": "{\n  \"id\": \"{{path.id}}\",\n  \"status\": \"on_the_way\"\n}" }
    }
  ]
}
```

`host` is optional. Headers are a list, not an object, because order and repeated names matter. The body is stored as text for the reason given in section 4.

## 12. Command line

```
mockeca run CornerMarket.mockeca --scenario "Everything down" --unmatched error --report mockeca.json
```

Same engine, no window. Made for CI. The app carries the command and installs it as a link at `/usr/local/bin/mockeca`, asking for the password when that folder needs it. **(proposal)** Also: `--port` (default 9090) and exit code 0 on a clean stop, 1 on a run error, 2 on bad usage. The report lists requests with no mock and mocks that no test used. Nobody can answer a breakpoint without a window, so "stop at breakpoint" returns the unmatched error and is listed in the report.

The command also runs on Linux. With `--new-certificate FILE` it makes a certificate for that run only and writes it to `FILE`, for the clients to trust; on Linux every run uses a certificate of its own. The Android emulator works on both; `--simulator` and `--system-proxy` need macOS.

## 13. Platform traps

- **iOS simulator** uses the Mac's network, so it needs the macOS system proxy on. Install the CA with `xcrun simctl keychain booted add-root-cert <file>`.
- **iPhone:** manual Wi-Fi proxy, install the profile, then turn on full trust under Settings, General, About, Certificate Trust Settings. Without that last step HTTPS still fails.
- **Android:** apps that target API 24 or later ignore user certificates by default. The debug build must allow them in `network_security_config`; the snippet is on the Devices screen. Show it whenever the app refuses the certificate.
- **Android emulator:** the Mac is `10.0.2.2`. Set with `adb shell settings put global http_proxy 10.0.2.2:9090`, and undo with `:0`. Always undo.
- **Certificate pinning** cannot be bypassed and Mockeca should not try. Detect the TLS failure, explain it and offer to pass the host through. **(proposal)** It is detected from the handshake: at once when the client says it does not accept the certificate; the second time when it only leaves, during the handshake or right after it with no request, the latter only for a host it never got through to, since clients open spare connections. The host shows in the traffic list, with why and a button that passes it through until Mockeca quits.
- **Some apps ignore the system proxy**, for example Flutter with the default Dart HTTP client. Say so in the help text when a device is connected but sends nothing.
- **System proxy:** save the previous settings before changing them and restore on quit. A small helper restores them if the app crashes, without waiting for the next launch. Keep working behind a company proxy (upstream proxy setting).
- **Company proxy:** with one set, the servers are reached through it, also those of hosts that are not read; addresses of this Mac and of the local network go straight. It takes no user and password yet. The macOS proxy in use may then be replaced, and is put back on quit. **(proposal)**
- **Leaf certificates:** include the host in Subject Alternative Name and the server authentication usage, and keep validity short (under 398 days). Apple platforms reject certificates that miss this.
- **Local network permission:** recent macOS versions ask the user before an app talks to devices on the local network. Test with a real phone.

## 14. Visual language

Native macOS look, system font, no custom window chrome. Exact values are in the `<style>` of `design/prototype/Main.dc.html`.

| Role | Light | Dark |
|---|---|---|
| Action, selection, breakpoint | `#0a64d8` | `#2f6fe0` |
| Simulated: text | `#a84600` | `#ffb070` |
| Simulated: background | `#ffeedd` | `#46301d` |
| Error | `#c0241b` | `#ff9188` |
| Text, secondary text | `#1d1d1f`, `#5f5f65` | `#f1f1f3`, `#b2b3ba` |

**Orange always means "this did not come from the server".** Do not use it for anything else, and always pair it with text, never color alone. Status 400 and above is red.

**Brand:** Palm `#E8730C`, Clay `#2B1712`, Broth `#FFC04D`, Coconut `#FFF4E6`. The name is written "Mockeca".

**Icon files** in `design/icon/`: `AppIcon.appiconset` is ready for an asset catalog; `mockeca-app-icon-full-bleed.svg` has no rounded corners, for Icon Composer; `menu-bar/` holds template images. Menu bar states: bowl with ladle = capturing, bowl without ladle = paused, blue dot on top = a request is stopped at a breakpoint. The dot is colored, so draw it as an overlay, because template images are single-color.
