# Privacy policy

This policy is for the CircuitForge program. Last changed on 28 December 2026.

CircuitForge has no account, no telemetry and no advertising. The project does not collect or receive any data about you or your designs. Your projects stay on your computer.

## When the program uses the internet

| When | Who is contacted | What is sent |
|---|---|---|
| At the start and every six hours, to look for a newer version | GitHub (`api.github.com`) | A normal web request with the program name `CircuitForge`. Like every web server, GitHub sees your IP address. Nothing about you or your project is added. |
| When you click **Update now** | GitHub | The request for the setup file |
| When you choose **AI model** in the AI chat and send a message | Only the address you entered | Your message, up to six recent turns, and limited project data: values, positions, pins, nets, parts, recent wires and planned tracks. If you entered a key, it is sent to that address. |

To turn the search for updates off, set the environment variable `CIRCUITFORGE_UPDATES` to `off`.

The AI chat starts with **Offline commands**, which send nothing. The suggested model address is on your own computer.

Links open in your browser. The drawing, the autorouter, the checks and the export work without the internet.

## Coding agents

When you connect a coding agent such as Claude, Codex or Cursor, it can read and change the project that is open in CircuitForge. CircuitForge hands the data to the agent on your computer. The agent is a separate program and may send that data to its provider. The provider's privacy policy applies to it. Setup and **Connect agents** only change the agents you tick.

## Other programs and services

- CircuitForge shows its window with Microsoft Edge WebView2, a part of Windows. See the [Microsoft privacy statement](https://privacy.microsoft.com/privacystatement).
- Updates come from GitHub. See the [GitHub privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement).
- KiCad is installed separately and used on your computer.

## What is kept on your computer

- Your projects, by default in `Documents\CircuitForge`. The undo history is in the `.circuitforge` folder beside each project.
- Settings, the list of KiCad parts, window data, and copies of agent settings from before a change, in `%LOCALAPPDATA%\CircuitForge`.

Uninstalling removes the program and its window data. Your projects and the copies of agent settings stay. You can delete them yourself.

## Questions

Open an [issue on GitHub](https://github.com/kirthivasan-mr/circuitforge/issues). Issues are public, so leave out anything private.
