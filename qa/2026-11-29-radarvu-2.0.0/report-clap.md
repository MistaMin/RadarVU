# Plugin QA: CLAP: RadarVU (OpenGrid)

| Check | Status | Detail |
|---|---|---|
| loads | PASS | CLAP: RadarVU (OpenGrid), 11 parameters |
| finite output | PASS | peak -3.5 dBFS |
| not silent | PASS | rms -14.9 dBFS |
| deterministic render | PASS | repeat differs by -240.0 dB |
| editor opens | PASS | 1100x613, 0.0% animates by itself |
| every parameter changes the sound | PASS |  |
| every parameter is shown in the GUI | PASS |  |
| state survives save and reopen | PASS |  |
| editor reopens | PASS | 5 close/open cycles |

| # | Parameter | Context | Audio | Visual |
|---|---|---|---|---|
| 0 | Meter type |  | excused (-240.0 dB) | ok (20.518%) |
| 1 | Reference level |  | excused (-240.0 dB) | ok (21.526%) |
| 2 | Target level |  | excused (-240.0 dB) | ok (5.953%) |
| 3 | True-peak ceiling |  | excused (-240.0 dB) | ok (21.934%) |
| 4 | Sweep window |  | excused (-240.0 dB) | ok (20.541%) |
| 5 | Display mode |  | excused (-240.0 dB) | ok (24.278%) |
| 6 | Radar resolution |  | excused (-240.0 dB) | ok (20.568%) |
| 7 | Colour skin |  | excused (-240.0 dB) | ok (30.665%) |
| 8 | Bypass |  | excused (-240.0 dB) | excused (22.471%) |
| 9 | Wet |  | excused (-240.0 dB) | excused (4.292%) |
| 10 | Delta |  | ok (-3.5 dB) | excused (22.132%) |
