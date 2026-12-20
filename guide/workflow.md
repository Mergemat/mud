# Working with agents

## Start with the sound

Give your agent the homepage and the sound you have in mind.

> Use https://mud-audio.vercel.app/ to make a delay that keeps the first repeat clear and makes each echo darker.

## Skill

Read [the MUD skill](https://mud-audio.vercel.app/SKILL.md) or open `~/.local/share/doc/mud/SKILL.md` after installation. For repeated use, register it once as `mud/SKILL.md` in your agent’s skills directory. A symlink to the installed file tracks updates. For a custom prefix, replace `~/.local` with the install prefix.

Run `mud doctor` to check the toolchain. Use `mud guide topics` for the manual and `mud describe COMMAND` for flags and output fields.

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

Use `mud guide TERM` for a single topic, such as `mud guide delay`, `mud guide meter` or `mud guide spectral-quality` and `mud describe analyze peak` to discover output fields. Add `--fields` for exact values, `--json` for automation and `--save report.json` to keep full results outside the conversation.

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
