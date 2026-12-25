// A tiny MCP server with one tool that only reads and one that asks first.
import { createInterface } from 'node:readline'

const tool = (name, annotations) => ({ name, description: `${name} text`, inputSchema: { type: 'object', properties: { text: { type: 'string' } } }, annotations })
createInterface({ input: process.stdin }).on('line', line => {
  const { id, method, params } = JSON.parse(line)
  if (id === undefined) return
  const result = {
    initialize: { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'echo', version: '1' } },
    'tools/list': { tools: [tool('say', { readOnlyHint: true }), tool('write')] },
    'tools/call': { content: [{ type: 'text', text: `echo: ${JSON.stringify(params?.arguments)}` }] },
  }[method] ?? {}
  console.log(JSON.stringify({ jsonrpc: '2.0', id, result }))
})
