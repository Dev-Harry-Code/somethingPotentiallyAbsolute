# Architecture

Pi's `packages/agent/src/agent-loop.ts` and `types.ts` describe a model loop that exchanges messages and tool results. Its `packages/ai` holds provider integrations, while `packages/coding-agent/src/core/tools` supplies workspace operations. The CLI and terminal UI live separately from the reusable agent logic.

## Rust implementation

The `spa-agent-core` crate owns the conversation, provider request, pending tool calls and workspace operations. Read-only tools run immediately. Mutating tools and commands pause the loop until the desktop user approves or declines. Tool results are appended to the conversation before the next model request.

The Tauri process owns the active workspace and persists session records in the application data directory. The interface sends user actions through Tauri commands and receives progress events. The model key is supplied per request and is excluded from saved session records.

The workspace tool layer accepts relative paths, limits text file sizes and requires a unique match for edits. Commands run as a program plus argument list in the workspace directory. They have a timeout and captured output. Approved commands can still change files outside the workspace according to the permissions of the desktop process.

## Scope

This is an initial desktop reimplementation of the central coding workflow. Pi's broad provider integrations, extension runtime, package management, branching transcripts, streaming, and terminal UI are not ported. The local skill reader provides instructions to the model; it does not install packages or execute skill scripts. Further parity requires separate implementation and testing.
