# Working with agents

Give your coding agent a new folder, the installed `mud` command and the sound you’re after. It can read the same short guides you can.

## Start with the sound

```sh
mud init Drift
cd Drift
```

Open that folder in your agent and try this brief.

> Make a ghostly stereo delay that melts away. Keep the first repeat clear, then let each echo get darker. Give me a web player and a matched comparison on the demo loop.

`mud init` writes an `AGENTS.md` and a local [skill](SKILL.md) at `.agents/skills/mud/SKILL.md`. The agent can work inside the project without a compiler checkout. Start in `Sound.mud` for DSP and `View.mudx` for the editor. Run `mud guide imports` to share controls and callbacks.

## Ask for evidence

```sh
mud inspect Sound.mud
mud test Sound.mud
mud audition Sound.mud --out out/pass1
mud analyze out/pass1/wet.wav --fields lufs,true_peak_dbtp
mud spectrum out/pass1/wet.wav --plot out/spectrum.png
```

Give the agent an audible goal, then ask it to save a short clip and check it. A plot can reveal where a resonance lives. A band measurement or a test with time windows can check whether a later change brought it back.

## Keep the context small

Use `mud guide delay` for a single topic and `mud describe analyze peak` to discover output fields. Add `--fields` for exact values, `--json` for automation and `--save report.json` to keep full results outside the conversation.

## MCP

For clients that support MCP, launch `mud mcp` over stdio with the plugin folder as the working directory. Configure an absolute path if the client cannot find your shell’s PATH.

```json
{
  "mcpServers": {
    "mud": { "command": "mud", "args": ["mcp"] }
  }
}
```

The default server offers six tools for guidance, inspection, listening, probing, auditioning and testing. Use `mud mcp --all-tools` for the 24-tool profile. Audio and image interpretation depend on the client and model. The CLI also works on its own.
