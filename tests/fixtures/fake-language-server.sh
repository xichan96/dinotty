#!/bin/sh
# A scripted language server for tests/lsp_socket.rs.
#
# It speaks just enough LSP over stdio to exercise the bridge: it answers
# `initialize`, asks the client for `workspace/configuration` once it is up,
# and serves one fixed definition inside the workspace root. Everything it
# receives is appended to $FAKE_LSP_LOG, one JSON-RPC message per line, so a
# test can see what the bridge actually let through.
#
# Only ASCII goes out on stdout: the frame length below counts characters.
set -u

log="${FAKE_LSP_LOG:-/tmp/dinotty-fake-language-server-events}"

note() {
  printf '%s\n' "$1" >> "$log"
}

# A message to the client, framed for stdio.
send() {
  printf 'Content-Length: %d\r\n\r\n%s' "${#1}" "$1"
}

# The string value of the first `name` field in the compact JSON `body`.
field() {
  printf '%s' "$2" | sed -n "s/.*\"$1\":\"\([^\"]*\)\".*/\1/p" | head -n 1
}

# The id of a request: the first numeric `id`, which is the top-level one.
request_id() {
  printf '%s' "$1" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p' | head -n 1
}

cr="$(printf '\r')"
root_uri=""

while :; do
  length=""
  # Header lines end at the empty line. `read` takes one line and no more, so
  # the body is still waiting for `dd` when the loop ends.
  while IFS= read -r line; do
    line="${line%"$cr"}"
    [ -n "$line" ] || break
    case "$line" in
      [Cc]ontent-[Ll]ength:*) length="$(printf '%s' "${line#*:}" | tr -d ' ')" ;;
    esac
  done
  [ -n "$length" ] || break
  body="$(dd bs=1 count="$length" 2>/dev/null)"
  [ -n "$body" ] || break
  method="$(field method "$body")"
  note "$body"

  case "$method" in
    initialize)
      root_uri="$(field rootUri "$body")"
      send '{"jsonrpc":"2.0","id":'"$(request_id "$body")"',"result":{"capabilities":{"textDocumentSync":1,"definitionProvider":true}}}'
      ;;
    initialized)
      # A server-to-client request the bridge has to answer itself.
      send '{"jsonrpc":"2.0","id":100,"method":"workspace/configuration","params":{"items":[{"scopeUri":"'"$root_uri"'","section":"rust-analyzer"},{}]}}'
      ;;
    textDocument/definition)
      send '{"jsonrpc":"2.0","id":'"$(request_id "$body")"',"result":{"uri":"'"$root_uri"'/main.rs","range":{"start":{"line":1,"character":8},"end":{"line":1,"character":13}}}}'
      ;;
    *)
      ;;
  esac
done
