# Plugin QA: LV2: RadarVU

| Check | Status | Detail |
|---|---|---|
| loads | PASS | RadarVU, 9 parameters |
| finite output | PASS | peak -5.0 dBFS |
| not silent | PASS | rms -15.0 dBFS |
| deterministic render | PASS | repeat differs by -240.0 dB |
| editor opens | SKIPPED | visual checks disabled |
| every parameter changes the sound | PASS |  |
| state survives save and reopen | PASS |  |
| editor reopens | SKIPPED | headless: OpenGrid9 runs without an editor window |

| # | Parameter | Context | Audio | Visual |
|---|---|---|---|---|
| 0 | Meter type |  | excused (-240.0 dB) | -  |
| 1 | Reference level |  | excused (-240.0 dB) | -  |
| 2 | Target level |  | excused (-240.0 dB) | -  |
| 3 | True-peak ceiling |  | excused (-240.0 dB) | -  |
| 4 | Sweep window |  | excused (-240.0 dB) | -  |
| 5 | Display mode |  | excused (-240.0 dB) | -  |
| 6 | Radar resolution |  | excused (-240.0 dB) | -  |
| 7 | Colour skin |  | excused (-240.0 dB) | -  |
| 8 | Freewheel | random state 1 | CONDITIONAL (-1.6 dB) | -  |
