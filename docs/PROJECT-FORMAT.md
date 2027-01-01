# The project folder

A project is a folder `Name.mockeca` of JSON files, meant for Git (SPEC section 11). Every file states `"version": 1`, and a key that no file knows is an error, so that a typo does not pass unnoticed. Mockeca writes two spaces of indent and a final newline, and writes a file only when its content changed.

```
CornerMarket.mockeca/
  project.json
  endpoints/get-v1-orders.json    one file per endpoint; its name is the id of the endpoint
  rules.json                      may be missing
  scenarios.json                  may be missing
  files/receipt.pdf               what file mocks send
  .local/                         per-user state, ignored by Git
```

## project.json

```json
{
  "version": 1,
  "hosts": [{ "pattern": "api.cornermarket.example", "action": "read" }],
  "unmatched": { "policy": "error", "status": 501 },
  "mask": ["x-session"]
}
```

| Key | Values |
|---|---|
| `hosts[].pattern` | A host, or `*.` and a domain for its subdomains |
| `hosts[].action` | `read`, `passThrough` or `block` |
| `unmatched.policy` | `pass` (default), `error` (with `status`, 501 by default), `drop` or `breakpoint` |
| `mask` | Names to hide besides the default ones (SPEC section 9) |

## An endpoint

```json
{
  "version": 1,
  "method": "GET",
  "host": "api.cornermarket.example",
  "path": "/v1/orders/:id",
  "match": { "by": "path" },
  "respond": { "mode": "fixed", "use": "on-the-way" },
  "breakpoint": { "request": false, "response": false },
  "mocks": [
    {
      "id": "on-the-way",
      "name": "On the way",
      "status": 200,
      "delayMs": 0,
      "headers": [["Content-Type", "application/json; charset=utf-8"]],
      "body": { "type": "text", "text": "{ \"id\": \"{{path.id}}\" }" }
    }
  ]
}
```

- `host` is optional. Without it, the endpoint is the same on every host.
- `path`: `:name` captures one segment and `*` matches anything. The query is not part of it.
- `match`: `{ "by": "path" }`, `{ "by": "query", "params": { "page": "2" } }`, `{ "by": "body", "field": "order.method", "value": "card" }` or `{ "by": "graphql", "operation": "SearchStores" }`.

`respond` says who answers when no scenario does. `use` names a mock by id, or `real` for the server. Every mode takes `delayMs`, which also applies to the server.

| `mode` | Other keys |
|---|---|
| `none` (default) | The unmatched policy decides |
| `real` | Always the server |
| `fixed` | `use`, and `once: true` to go back to no mock after one use |
| `sequence` | `steps: [{ "use": "…", "times": 2 }]`, `end: "stay"` (default) or `"restart"` |
| `random` | `choices: [{ "use": "…", "percent": 30 }]`; what is left goes to the server |

A mock has `status` (200 when left out), `delayMs`, `headers` as pairs and a `body`: `{ "type": "text", "text": "…" }` or `{ "type": "file", "file": "files/receipt.pdf" }`. A mock with `"failure": "noConnection"` or `"timeout"` answers with no response.

## rules.json

```json
{
  "version": 1,
  "rules": [
    {
      "id": "catalog-down",
      "name": "Catalog down",
      "enabled": true,
      "method": "GET",
      "path": "/v1/products*",
      "when": [{ "field": "status", "op": "is", "value": "200" }],
      "then": [
        { "do": "setStatus", "status": 500 },
        { "do": "replaceBody", "text": "{ \"error\": \"internal\" }" }
      ]
    }
  ]
}
```

- `method` left out means any. Without conditions, the rule always matches.
- `field`: `status`, `responseBody`, `requestBody`, `requestHeader`, `query`, `pathParam`, `cookie` or `call`. The header, parameter or cookie fields take a `name`.
- `op`: `is`, `isNot`, `contains`, `greaterThan`, `lessThan`, `exists`, `notExists` or `matches` (a regular expression).
- `join`: `and` (default) or `or`, for each condition after the first. `and` binds tighter.
- `do`: `setStatus`, `replaceBody`, `changeField` (`path` such as `items.0.price`, and `value`), `wait` (`seconds`), `drop` or `breakpoint`.
- `changeField` changes that field and no other byte. `value` is JSON, or else taken as a string. A key that is missing is added to its object; without something on the way to it, nothing changes.
- A rule with an expression that cannot be read, or a status that is not one, is refused when the project is loaded.

## scenarios.json

```json
{
  "version": 1,
  "scenarios": [
    {
      "name": "Payment declined",
      "choices": { "post-v1-payments": { "mock": "declined" }, "get-v1-orders": "real" },
      "unmatched": { "policy": "error" },
      "rules": "project"
    }
  ]
}
```

- `choices` is by endpoint id: `"real"`, `{ "mock": "id" }`, `"serverError"`, `"noConnection"` or `"breakpoint"`. An endpoint left alone means the server.
- `rules`: `"project"` (default), `"none"` or `{ "only": "rule-id" }`.

## `.local/recordings/<endpoint>/<id>.json`

A response of the server, saved on this computer. `.local` is in `.gitignore`: recordings are not shared with the project. Secrets are hidden before the file is written (SPEC section 9). At most 20 are kept for each endpoint, and the oldest go.

| Key | Value |
|---|---|
| `version` | `1` |
| `recordedAtMs` | when, in milliseconds since 1970 |
| `status` | the status of the response |
| `headers` | list of `[name, value]`, without those of the transfer |
| `body` | text; left out when the response has none |
| `request.method` | such as `GET` |
| `request.target` | path and query |
| `request.headers` | list of `[name, value]` |
| `request.body` | text; left out when the request has none or it is not text |

Only what is text can be recorded. Using a recording, or editing it, copies it into a mock of the endpoint.
