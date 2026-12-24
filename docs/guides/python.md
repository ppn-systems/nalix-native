# Python guide

How to use the package [`nalix`](../../clients/python). It contains the Rust client, so it behaves like it. The packets are
those of the [example contracts](../../examples/contracts).

```bash
pip install nalix
```

## Sessions

```python
import nalix

with nalix.Session("wss://example.com/ws/", auto_reconnect=True) as session:  # or tcp://host:port
    reply = session.request(nalix.Packet(0x0200, b"hello"))
    print(len(reply.payload), "bytes")
```

`with` connects, resumes the session or runs the handshake, and closes at the end. Without it, call
`connect_with_resume()` and `close()`.

Calls block, but other threads go on: a `Session` can be used from any number of them at once. Times are in seconds, and
`math.inf` sets no limit. Ctrl+C ends a call that waits, but does not take back what was sent. A session does not survive
`fork()`: make another one in the child.

## asyncio

```python
import asyncio
import nalix
from nalix import aio

async def main() -> None:
    async with aio.Session("wss://example.com/ws/") as session:
        requests = (session.request(nalix.Packet(0x0200, b"%d" % i)) for i in range(100))
        replies = await asyncio.gather(*requests)

asyncio.run(main())
```

The calls are the same, awaited. `send`, `channel` and the callbacks do not wait, so they are not awaited. Callbacks run
on the event loop and may be coroutine functions.

## Packets

Generate `packets.py` with [NxProto](nxproto.md) and its option `--python`. Sessions send and return its classes:

```python
from packets import ChatMessage, HistoryItem, HistoryQuery, LoginReply, LoginRequest, LoginStatus

def chat(session: nalix.Session) -> None:
    reply = session.request(LoginRequest(user="ana", password="secret"), LoginReply)
    if reply.status != LoginStatus.ACCEPTED:
        return

    session.on(ChatMessage, lambda chat: print(chat.sender, chat.text))
    session.send(ChatMessage(text="hello"))

    for item in session.stream(HistoryQuery(limit=50), HistoryItem):
        print(item.text)
```

- Where a class is asked for, an opcode gives raw packets with that opcode, and `nalix.Packet` those with any.
- `channel` collects pushes instead of calling back. Its `try_receive` never blocks, so a game loop can read it every
  frame. Streams and channels end when the connection does; `cancel()` ends one from another thread.
- `collect` receives a whole stream as a list and leaves out a last packet that only ends the stream. `stream` yields it.

What the members of a packet become is in the [type mapping](../type-mapping.md).

## Failures

Everything raises `nalix.NalixError`, whose `code` is one of the [status codes](../protocol.md#status-codes). When the
server rejected a request it also has `reason`, `advice` and `retry_after`.

```python
from nalix import NalixError, StatusCode

try:
    reply = session.request(LoginRequest(user="ana", password="secret"), LoginReply, timeout=3, retry_count=2)
except NalixError as error:
    if error.code is not StatusCode.DEADLINE_EXCEEDED:
        raise
```

An exception in a callback has no caller to go to. It ends up in `sys.unraisablehook`, which prints it, and in `asyncio`
in the exception handler of the loop. The other callbacks run on. One in a filter such as `matches` goes to the caller.
The filter of a request holds up the connection while it runs, so it should be quick and cannot use the session.

## Reconnects

With `auto_reconnect` a lost connection is opened again and the session resumed. When the server does not know the session
any more, a handshake makes a new one, and the server has forgotten who you are: log in again in `on_reauthenticate`.

```python
def log_in(session: nalix.Session) -> None:
    reply = session.request(LoginRequest(user="ana", password="secret"), LoginReply)
    if reply.status != LoginStatus.ACCEPTED:
        raise PermissionError("The login was refused")

session = nalix.Session("wss://example.com/ws/", auto_reconnect=True, on_reauthenticate=log_in)
```

Requests of other threads wait until the hook has returned. An exception in it counts as a failed attempt, and the next one
follows. With `nalix.aio` too, the hook is a plain function that gets the blocking session.

## Server key

Pin the key of the server with `server_public_key` where you can. Otherwise the first key is trusted: store it from
`on_server_key_trusted` and pin it from then on.

## Building it

There are packages for the platforms in [compatibility](../compatibility.md). Elsewhere `pip` compiles the package, for
which Rust has to be installed. In the repository, with a virtual environment active:

```bash
cd clients/python && pip install maturin pytest && maturin develop && python -m pytest
```
