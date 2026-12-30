# Web Assistant

<img src="icon.png" alt="Web Assistant" width="192" />

**Web Assistant** is a Rust-based browser automation tool that lets you create and run workflows to automate web tasks. It provides a powerful workflow system with a JSON-based configuration, supporting browser interactions, AI agent tasks, system actions, and complex control flow.

[Open an issue to request features](https://github.com/Aktyn/web-assistant/issues/new)

[![kofi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/U6J222F0OJ)

* [Features](#features)
  + [Showcase](#showcase)
* [Installation](#installation)
  + [Prerequisites](#prerequisites)
  + [From Source](#from-source)
  + [Install Locally](#install-locally)
* [Quick Start](#quick-start)
  + [1. Create a default configuration](#1-create-a-default-configuration)
  + [2. Create a Workflow](#2-create-a-workflow)
  + [3. Run the Workflow](#3-run-the-workflow)
* [Workflow Reference](#workflow-reference)
  + [Top-Level Fields](#top-level-fields)
  + [Step Types](#step-types)
  + [Dynamic String Values](#dynamic-string-values)
* [Configuration](#configuration)
* [CLI Commands](#cli-commands)
* [Development](#development)
  + [Running Tests](#running-tests)
  + [Building](#building)
  + [Code Style](#code-style)

## Features

- **Workflow Engine**: Define complex automation workflows using JSON/JSONC files
- **Browser Automation**: Control browsers (Chrome/Firefox) via CDP (Chrome DevTools Protocol)
- **Page Actions**: Navigate, click, input text, evaluate JavaScript on pages
- **AI Agent Integration**: Run AI agents to perform tasks with configurable prompts and step limits
- **System Actions**: Send notifications, open URLs in default browser
- **Control Flow**: Conditions, loops (for-each), procedures, and context management
- **Dynamic Values**: Template system with `{{ context.xyz }}` and `{{ url.property }}` placeholders
- **Multi-page Support**: Work with multiple browser tabs/pages simultaneously
- **Watchdogs**: Built-in handling for popups, captchas, crashes, permissions, downloads, and security dialogs
- **JSONC Support**: Configuration and workflow files support comments and trailing commas
- **Configuration**: Flexible JSONC configuration with browser, agent, and TUI settings
- **Cross-platform**: Runs on Linux, macOS, and Windows
- **Terminal User Interface (TUI)**: Interactive terminal interface for managing and running workflows with syntax highlighting, external file editing, and real-time monitoring

### Showcase

  <img src="showcase/tui-1.webp" alt="TUI Workflows" width="832"/>

  <img src="showcase/tui-2.webp" alt="TUI Monitoring" width="832"/>

  <img src="showcase/tui-3.webp" alt="TUI Files" width="900"/>

## Installation

 ### Prerequisites

- **Rust** 1.80+ (install via [rustup](https://rustup.rs/))
- **Chrome/Chromium** or **Firefox** browser installed
- **Node.js** (optional, for some advanced features)

### From Source

```bash
# Clone the repository
git clone https://github.com/yourusername/web-assistant.git
cd web-assistant

# Build the project
cargo build --release

# The binary will be at ./target/release/web-assistant
```

### Install Locally

```bash
cargo install --path crates/app
```

## Quick Start

### 1. Create a default configuration

```bash
web-assistant init-config
```

This creates a `config.jsonc` file in the current directory with default settings (JSONC format supports comments).

### 2. Create a Workflow

Create a workflow file (e.g., `my-workflow.json`):

```json
{
  "name": "Example Workflow",
  "description": "A simple workflow that navigates to a website",
  "steps": [
    {
      "type": "page-action",
      "pageIndex": 0,
      "action": {
        "type": "navigate",
        "url": "https://example.com"
      }
    }
  ]
}
```

For a comprehensive example showing all step types, run:

```bash
web-assistant explain-workflow --include-example
```

This will output a complete workflow JSON with all step types demonstrated.

### 3. Run the Workflow

```bash
web-assistant run --workflow my-workflow.json
```

Or specify a custom config path (config.jsonc):

```bash
web-assistant -c /path/to/config.jsonc run --workflow my-workflow.json
```

You can also run workflows by name (if they're in the configured workflows directory):

```bash
web-assistant run --workflow "My Workflow Name"
```

## Workflow Reference

Workflows are defined in JSON/JSONC files with the following structure:

### Top-Level Fields

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `name` | string | Yes | Workflow name |
| `description` | string | No | Human-readable description |
| `procedures` | array | No | Reusable procedure definitions |
| `steps` | array | Yes | Main workflow steps |
| `network_connection_timeout_sec` | number | No | Network timeout (default: 600) |

### Step Types

#### Page Action (`page-action`)
Interact with web pages:

```json
{
  "type": "page-action",
  "pageIndex": 0,
  "action": {
    "type": "navigate",
    "url": "https://example.com"
  }
}
```

**Action Types:**
- `navigate` - Navigate to a URL
- `input` - Type text into an input field (clears first)
- `click` - Click an element (optionally wait for navigation)
- `evaluate` - Execute JavaScript on the page

**Input Action Example:**
```json
{
  "type": "page-action",
  "pageIndex": 0,
  "action": {
    "type": "input",
    "selector": "#username",
    "value": "myusername"
  }
}
```

**Click Action Example:**
```json
{
  "type": "page-action",
  "pageIndex": 0,
  "action": {
    "type": "click",
    "selector": "#submit-btn",
    "waitForNavigation": true
  }
}
```

**Evaluate Action Example:**
```json
{
  "type": "page-action",
  "pageIndex": 0,
  "action": {
    "type": "evaluate",
    "script": "return document.title;",
    "contextName": "pageTitle"
  }
}
```
- `script` - Either path to JavaScript file or inline code
- `contextName` - Optional context name to store the return value

#### Agent (`agent`)
Run an AI agent to perform a task:

```json
{
  "type": "agent",
  "task": "Find the login button and click it",
  "maxSteps": 64,
  "historyOutput": "./agent-history.json",
  "promptMode": "standard"
}
```

**Prompt Modes:** `standard`, `no-thinking`, `flash`

#### System Action (`system-action`)
Perform system-level actions:

```json
{
  "type": "system-action",
  "action": {
    "type": "notify",
    "message": "Workflow completed!"
  }
}
```

**Action Types:**
- `notify` - Send system notification
- `open-url` - Open URL in default browser

#### Condition (`condition`)
Conditional execution with different condition types:

**Match Regex:**
```json
{
  "type": "condition",
  "condition": {
    "type": "match-regex",
    "value": "{{ url.hostname }}",
    "pattern": "example\\.com"
  },
  "then": [{ "type": "page-action", ... }],
  "else": [{ "type": "system-action", ... }]
}
```

**Truthy:**
```json
{
  "type": "condition",
  "condition": {
    "type": "truthy",
    "value": "{{ context.loggedIn }}"
  },
  "then": [],
  "else": [{ "type": "wait", "duration": 5000 }]
}
```

**Equal:**
```json
{
  "type": "condition",
  "condition": {
    "type": "equal",
    "left": "{{ context.counter }}",
    "right": "5"
  },
  "then": [{ "type": "system-action", "action": { "type": "notify", "message": "Counter reached 5!" } }],
  "else": []
}
```

**Has Element:**
```json
{
  "type": "condition",
  "condition": {
    "type": "has-element",
    "selector": "#login-form"
  },
  "then": [],
  "else": []
}
```

#### For Each (`for-each`)
Iterate over arrays or files:

```json
{
  "type": "for-each",
  "contextName": "items",
  "items": {
    "type": "file",
    "sourceFile": "./data/items.txt"
  },
  "preserveContext": false,
  "order": "random",
  "steps": [
    { "type": "page-action", "action": { "type": "navigate", "url": "https://example.com" } }
  ],
  "onError": null
}
```

**Iteration Items Types:**
- `file` - Read items from a file (one per line)

#### Run Procedure (`run-procedure`)
Execute a defined procedure:

```json
{
  "type": "run-procedure",
  "procedure": "my-procedure"
}
```

#### Update Context (`update-context`)
Manage workflow context:

```json
{
  "type": "update-context",
  "key": "lastUpdated",
  "value": "2024-01-15T10:30:00Z"
}
```

*Note: Dynamic timestamps are not yet a built-in feature. Use static values or set them via an agent step.*

#### Wait (`wait`)
Pause execution:

```json
{
  "type": "wait",
  "duration": 1000
}
```

#### Abort (`abort`)
Stop workflow with error:

```json
{
  "type": "abort",
  "message": "Something went wrong"
}
```

### Dynamic String Values

Use `{{ ... }}` placeholders in string fields:

**Context Values:**
- `{{ context.name.property }}` - Access context values (e.g., `{{ context.user.name }}`)

**Current URL Properties:**
- `{{ url.pathname }}` - Current URL pathname
- `{{ url.hostname }}` - Current URL hostname
- `{{ url.protocol }}` - Current URL protocol (http/https)
- `{{ url.domain }}` - Current URL domain
- `{{ url.port }}` - Current URL port
- `{{ url.query }}` - Current URL query string
- `{{ url.path }}` - Alias for pathname
- `{{ url.host }}` - Alias for hostname
- `{{ url.scheme }}` - Alias for protocol
- `{{ url.querystring }}` - Alias for query

*Note: The `{{ currentTime }}` placeholder shown in some examples is not yet implemented as a built-in feature.*

## Configuration

The `config.jsonc` file (JSONC format - JSON with comments) controls browser, agent, and TUI settings:

```jsonc
{
  // Workflows directory (relative to config file or absolute)
  "workflowsDirectory": "./workflows",

  // Optional TUI color theme
  "tuiColors": {
    "background": "#1e1e2e",
    "foreground": "#cdd6f4",
    "accent": "#89b4fa"
  },

  // Browser configuration
  "browser": {
    "headless": false,
    "executablePath": "/usr/bin/chromium",
    "userDataDir": "/tmp/browser-data",
    "downloadsDir": "/tmp/downloads",
    "cdpUrl": "http://localhost:9222",
    "proxy": "socks5://127.0.0.1:9050"
  },

  // AI Agent configuration
  "agent": {
    "model": "gpt-4",
    "apiKey": "your-api-key",
    "baseUrl": "https://api.openai.com/v1"
  }
}
```

Run `web-assistant explain-config` to see all configuration options with documentation.

## CLI Commands

```bash
# Run a workflow
web-assistant run --workflow <name-or-path>

# Initialize default config
web-assistant init-config [--output-path <path>]

# Explain configuration options
web-assistant explain-config

# Explain workflow structure (with example)
web-assistant explain-workflow [--include-example]

# Launch the TUI (Terminal User Interface) - run without any command
web-assistant
```

## Development

### Running Tests

```bash
# Run all tests
cargo test

# Run tests for a specific crate
cargo test -p workflow
cargo test -p browser
cargo test -p agent
```

### Building

```bash
# Debug build
cargo build

# Release build (optimized)
cargo build --release

# Check for errors without building
cargo check
```

### Code Style

The project uses strict clippy lints. Run `cargo clippy` before committing.

## License

This project is licensed under the MIT License - see the LICENSE file for details.

---

**Web Assistant** - Automate the web with Rust ⚡
