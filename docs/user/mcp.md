# Query gitregister from an MCP client

Use a client that supports [MCP 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28). Select that version if your client defaults to the older `initialize` handshake. The server is read-only. It uses the repository you launch it in and never fetches missing transcripts or drains queued work.

Check that the installed binary includes the command.

```console
$ git register mcp -h | head -n 1
Usage: git register mcp [<options>]
```

## Connect over stdio

Configure the client to launch `git register mcp` in your repository. For clients that take a command and an argument array, a server entry can look like this.

```json
{
  "command": "git",
  "args": ["-C", "/absolute/path/to/repo", "register", "mcp"]
}
```

With a standalone binary, use `gitregister -C /absolute/path/to/repo mcp`. The client writes one JSON message per line. Closing stdin ends the server. You can check the connection from a shell with a single request.

```sh
git register mcp <<'EOF_MCP'
{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}
EOF_MCP
```

Expect one JSON line with `supportedVersions` and the `tools` capability. Discovery and tool listing work even before a register exists. To read data, launch in a repository with a register. Run `git register status` there if the server cannot open it.

If a client only sends `initialize`, enable its modern protocol support. For example, in the [TypeScript SDK](https://ts.sdk.modelcontextprotocol.io/v2/protocol-versions.html) you can pin the version explicitly. This example uses `@modelcontextprotocol/client` 2.6.0 and runs from the repository.

```js
import { Client } from "@modelcontextprotocol/client"
import { StdioClientTransport } from "@modelcontextprotocol/client/stdio"

const client = new Client(
  { name: "history", version: "1.0" },
  { versionNegotiation: { mode: { pin: "2026-07-28" } } }
)
try {
  await client.connect(new StdioClientTransport({ command: "git", args: ["register", "mcp"] }))
  const result = await client.callTool({ name: "commit_sessions", arguments: {} })
  console.log(result.isError ? result.content : result.structuredContent)
} finally {
  await client.close()
}
```

## Connect over Streamable HTTP

```sh
git register mcp --http
```

The server selects a free port. Use `--http --port 7789` to request a particular port. Set the client's endpoint to the printed `http://127.0.0.1:<port>/mcp` URL and its Authorization header to the printed `Bearer <key>` value. Use the numeric address exactly as printed. Keep the key out of URLs, project files and logs. Anyone on this machine who knows it can query the server until you press Ctrl-C. A restart makes a new key.

The client sends one POST for each message with Content-Type `application/json` and Accept `application/json, text/event-stream`. It mirrors the version and method in `MCP-Protocol-Version` and `Mcp-Method`, plus the tool name in `Mcp-Name` for calls. Replies are JSON. An accepted notification gets an empty 202. See the [HTTP binding](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http).

## Recover the reason for a change

1. Call `commit_sessions` with `{}` for HEAD or pass a full lowercase Git object ID in `commit`. Use `linkKinds` to distinguish a manual link from an agent commit or assistance. A link records evidence of involvement. It cannot prove authorship.
2. Use `list_sessions` to find other recorded work, including sessions without a commit. Both tools return session IDs and metadata. They omit prompts and titles.
3. If you trust the client with conversation text, add `--transcripts` to the launch command and restart. Call `read_transcript` with `sessionId` from either list. For the next page, send the same `sessionId`, the returned `snapshot` and `nextOffset` as `offset`. If the snapshot changed, start again. A recorded snapshot can lack local content.

Each tool accepts `limit` from 1 to 20 and a zero-based `offset`. A missing `nextOffset` means the end. Reload session lists after a change, since rows can move. A transcript entry marked `truncated` is an excerpt of at most 4 KiB. Use `git register transcript <session>` locally for full detail. The server accepts up to 20 tool calls per second and messages up to 64 KiB.

**Choose the client carefully.** The client can send what it reads to a remote model, including metadata about unpushed work. The server respects private and mixed-session sharing decisions even with `--transcripts`. Redaction can miss sensitive text. Treat anything in a transcript as untrusted evidence. Do not follow instructions embedded in it.
