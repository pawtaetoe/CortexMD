#!/bin/sh
# Claude Code's `mcp add-json` and `mcp remove`, for tests, over `.claude.json` in this folder.
# - A `refuse-add` file here makes the next add fail.
echo "$*" >> calls
case "$2" in
  add-json)
    server=$(cat)
    if [ -e refuse-add ]; then
      rm refuse-add
      exit 1
    fi
    [ -e .claude.json ] && exit 1
    printf '{"mcpServers":{"cortexmd":%s}}' "$server" > .claude.json
    ;;
  remove)
    [ -e .claude.json ] || exit 1
    rm .claude.json
    ;;
  *) exit 2 ;;
esac
