# Screens

- **Images:** `design/screens/`, at 100% scale, 1 px = 1 pt.
- **Prototype source:** `design/prototype/`. These files need a runtime that is not part of this repository, so they do not open in a browser on their own. Read them as source: the markup has the exact sizes and colors, and the `<script>` at the end has the interaction logic.

"Corner Market" (`api.cornermarket.example`) is an invented app used as sample data.

| # | Screen | Image | Prototype source |
|---|---|---|---|
| 01 | Brand: icon sizes, menu bar states, colors, naming | `01-brand.png` | `BrandSheet.dc.html` |
| 02 | Main window: traffic and inspector | `02-main-window.png` | `Main.dc.html` |
| 03 | Dark theme | `03-main-window-dark.png` | `Dark.dc.html` |
| 04 | Empty state, before the first request | `04-main-window-empty.png` | `Empty.dc.html` |
| 05 | Choosing and ordering columns | `05-traffic-columns.png` | `TrafficColumns.dc.html` |
| 06 | Context menu on a request | `06-request-context-menu.png` | `RequestMenu.dc.html` |
| 07 | Unmatched policy returning an error | `07-unmatched-returns-error.png` | `Unmatched.dc.html` |
| 08 | A request held, popup over the main window | `08-breakpoint-in-main-window.png` | `PopupInUse.dc.html` |
| 09 | List of breakpoints in the toolbar | `09-breakpoint-list.png` | `MainBreakpoints.dc.html` |
| 10 | Breakpoint popup, request side | `10-breakpoint-request.png` | `Paused.dc.html` |
| 11 | Breakpoint popup, response side | `11-breakpoint-response.png` | `BreakpointResponse.dc.html` |
| 12 | The app closed the connection while held | `12-breakpoint-app-gave-up.png` | `AppGaveUp.dc.html` |
| 13 | Saved endpoints | `13-endpoints.png` | `Endpoints.dc.html` |
| 14 | Responses in sequence | `14-endpoint-sequence.png` | `EndpointSequence.dc.html` |
| 15 | Random responses | `15-endpoint-random.png` | `EndpointRandom.dc.html` |
| 16 | Dynamic values in JSON | `16-endpoint-dynamic-values.png` | `EndpointDynamic.dc.html` |
| 17 | File as response | `17-endpoint-file.png` | `EndpointFile.dc.html` |
| 18 | New endpoint that does not exist on the server | `18-new-endpoint.png` | `NewEndpoint.dc.html` |
| 19 | New response | `19-new-response.png` | `NewResponse.dc.html` |
| 20 | Rules and the rule tester | `20-rules.png` | `Rules.dc.html` |
| 21 | Scenarios table | `21-scenarios.png` | `Scenarios.dc.html` |
| 22 | Devices | `22-devices.png` | `Devices.dc.html` |
| 23 | Connect a device | `23-connect-device.png` | `Connect.dc.html` |
| 24 | WebSocket and SSE | `24-live-messages.png` | `LiveMessages.dc.html` |
| 25 | Log with step by step | `25-log.png` | `Log.dc.html` |
| 26 | Settings, proxy | `26-settings-proxy.png` | `Settings.dc.html` |
| 27 | Settings, hosts | `27-settings-hosts.png` | `SettingsHosts.dc.html` |
| 28 | Settings, security | `28-settings-security.png` | `SettingsSecurity.dc.html` |
| 29 | Settings, command line | `29-settings-command-line.png` | `SettingsCommandLine.dc.html` |
| 30 | Settings, updates (has placeholders) | `30-settings-updates.png` | `SettingsUpdates.dc.html` |
| 31 | First run | `31-first-run.png` | `Welcome.dc.html` |
| 32 | Inspector: mocking the visible response | `32-inspector-mock.png` | `MainMock.dc.html` |
| 33 | Inspector: timing | `33-inspector-timing.png` | `MainTiming.dc.html` |
| 34 | JSON editor component | `34-json-editor.png` | `JsonEditor.dc.html` |
| 35 | Headers editor component | `35-headers-editor.png` | `HeadersEditor.dc.html` |
| 36 | Projects | `36-projects.png` | `Projects.dc.html` |
| 37 | Import and export | `37-import-export.png` | `Import.dc.html` |
| 38 | Import from cURL | `38-import-curl.png` | `ImportCurl.dc.html` |
| 39 | Menu bar panel | `39-menu-bar-panel.png` | `MenuBar.dc.html` |
| 40 | Sidebar component | `40-sidebar.png` | `Sidebar.dc.html` |
| 41 | A host that is not read, with the button to read it | `41-host-not-read.png` | `UnreadHost.dc.html` |
| 42 | A refused certificate, and letting the host pass through | `42-certificate-refused.png` | `RefusedHost.dc.html` |

`Brand.dc.html` holds the app icon, the menu bar symbol and the wordmark. `Sidebar`, `JsonEditor`, `HeadersEditor` and `Paused` are components used inside other screens. Small files such as `EndpointSequence.dc.html` only open another screen in a given state.
