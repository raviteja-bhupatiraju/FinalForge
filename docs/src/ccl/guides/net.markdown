# Net: web APIs, schedules, mail and sockets

The **Net** package adds non-visual service components to the Tool Palette
(page **Net**): you drop one on a form or a data module, set a few properties
in the Object Inspector, and handle its events. It is one of the packages Final
Forge installs by default (**Component > Reset Packages** installs it again if
you removed it; **Component > Rebuild Packages** rebuilds it).

A program that has one of these components depends on the package: Final Forge
adds `ccl-net = { path = ".../packages/net" }` to the project's `Cargo.toml`
when you save the form, and the code says `ccl_net::RestClient` and so on.

| Component | What it does |
|---|---|
| `RestClient` | HTTP requests with headers, timeout, retries and a small cache; fills a `MemDataSet` from a JSON answer |
| `AuthProvider` | Basic, Bearer, API key or OAuth 2 (client credentials) for a `RestClient` |
| `Scheduler` | named jobs on an interval or a cron line |
| `MailSender` | SMTP mail, with HTML and attachments |
| `SocketClient`, `SocketServer` | TCP, messages cut at a delimiter |
| `WebSocketClient` | `ws://` and `wss://` text messages |
| `MessageQueue` | publish and subscribe by topic inside the program |

Every component's events arrive on the user interface thread, so a handler may
touch controls directly. The [component reference](../components/index.html)
lists the properties and events of each one.

## Showing a web API in a grid, without code

1. Drop a `MemDataSet`, a `DataSource` and a `DBGrid` on the form (or put the
   first two on a data module; see [Data access](data-access.markdown)).
   Set the data source's `DataSet` to the memory dataset and the grid's
   `DataSource` to the data source.
2. Drop a `RestClient` from the **Net** page. Set `BaseUrl` (for example
   `https://api.example.com`), `DataSet` to the `MemDataSet`, and `RootPath`
   when the records are not the whole answer: `data.items` or `/data/items`
   (names, and numbers for positions in an array).
3. Call `Get` from a button's handler. Every 2xx answer fills the dataset: the
   answer must be JSON, either an array of objects or the array that `RootPath`
   names. The grid shows the records.

In code that is `rest_client1.get(app, "/users")`; from a button, put the call in
its `OnClick` handler.

`Get`, `Post`, `Put`, `Delete` and `Execute(method, path, body)` do the sending.

## The answer and the errors

- `OnResponse` fires for a 2xx answer, with `Status`, `Body` and `FromCache`.
- `OnError` fires when there is no answer (`Status` 0, `Message` says why) or the
  answer is not 2xx (`Status` and `Body` have it).
- `OnBeforeRequest` lets you change the method, URL, headers (`Name: Value`
  lines) and body, or set `Cancel` to not send.
- `Async` (on by default) sends from a worker thread; with it off the call waits
  and the events fire before it returns. `Cancel` drops an answer still on its way.
- `TimeoutMs`, `Retries` and `CacheSeconds` (GET answers newer than that are
  served from memory; 0 is off). `Headers` are sent with every request.

## Sending changes back

`ApplyUpdates` sends the cached changes of a `MemDataSet` to the web API: set
`Resource` (for example `/users`) and `KeyField`, and it sends POST for inserted
records, PUT to `Resource/<KeyField value>` for changed ones and DELETE for
deleted ones. When all of them went through they are committed and `OnApplied`
fires with the count.

## Signing in

Drop an `AuthProvider`, choose its `Kind` and point the client's `Auth` at it:

| `Kind` | Properties used |
|---|---|
| `akBasic` | `UserName`, `Password` |
| `akBearer` | `Token` |
| `akApiKey` | `Token`, sent in the header named `HeaderName` (default `X-API-Key`) |
| OAuth 2 client credentials | `TokenUrl`, `ClientId`, `ClientSecret`, `Scope`; the token is fetched when needed and kept until it expires |

Do not save secrets in the form file if it goes to version control: set the
property in code from an environment variable.

## Scheduler

`Jobs` is a collection (its editor opens from the Object Inspector); each job has
a `Name`, a `Schedule` and `Enabled`. A schedule is `every 30s`, `every 5m`,
`every 1h`, or a cron line with five fields (`30 3 * * 1-5`: 03:30 on weekdays).
Set `Active` (or call `Start`) and `OnRun` fires, with the job's name and index, for
each job that is due; a job fires at most once per second, and a cron job once per
matching minute. `OnError` fires once per start for a schedule that does not parse.
A handler that takes long should hand the work to a thread or to a `RestClient`,
since `OnRun` runs on the user interface thread. Code can add a job with `AddJob`.

## MailSender

Set `Host`, `Port`, `Security` (None, StartTls or Tls), `UserName` and `Password`
(or `PasswordEnv`, the name of an environment variable that holds it), then
`From`, `To`, `Cc`, `Bcc`, `Subject`, `Body`, `Html` and `Attachments`, and call
`Send` (or `SendTo(to, subject, body)`). `OnSent` or `OnError` reports the result.

## Sockets, WebSockets and queues

- `SocketClient` (`Host`, `Port`, `Delimiter`, `TimeoutMs`) has `Connect`, `Send`
  and `Close`; `OnConnect`, `OnMessage`, `OnClose` and `OnError`.
- `SocketServer` (`Port`, `BindAddress`, `Delimiter`) has `Listen`, `Stop`, `SendTo`
  (a client id), `Broadcast` and `Disconnect`; `OnClientConnect`, `OnMessage` (with the
  client's id), `OnClientClose` and `OnError`.
- `WebSocketClient` (`Url`) has `Connect`, `Send` and `Close` with the same events as
  `SocketClient`.
- `MessageQueue` (`Channel`) is publish and subscribe between the components, forms
  and threads of one program: `Subscribe` takes a topic pattern (`orders/+/paid`
  matches one level, `orders/#` the rest), `Publish(topic, payload)` returns how many
  subscribers got it, and `OnMessage` receives it.

## What is not done

- A `RestClient` speaks HTTP and HTTPS with text bodies, and fills a dataset from JSON
  only (no XML).
- There are no samples or templates for the Net components in New Items yet.
