# Plugin QA: AU: RadarVU (OpenGrid)

| Check | Status | Detail |
|---|---|---|
| loads | PASS | AU: RadarVU (OpenGrid), 11 parameters |
| finite output | PASS | peak -3.5 dBFS |
| not silent | PASS | rms -14.9 dBFS |
| deterministic render | PASS | repeat differs by -240.0 dB |
| editor opens | PASS | 1100x613, 4.9% animates by itself |
| every parameter changes the sound | PASS |  |
| every parameter is shown in the GUI | PASS |  |
| state survives save and reopen | PASS |  |
| editor reopens | PASS | 5 close/open cycles |

| # | Parameter | Context | Audio | Visual |
|---|---|---|---|---|
| 0 | Display mode |  | excused (-240.0 dB) | ok (21.464%) |
| 1 | Colour skin |  | excused (-240.0 dB) | ok (23.715%) |
| 2 | Meter type |  | excused (-240.0 dB) | ok (17.654%) |
| 3 | Radar resolution |  | excused (-240.0 dB) | ok (19.194%) |
| 4 | True-peak ceiling |  | excused (-240.0 dB) | ok (18.633%) |
| 5 | Reference level |  | excused (-240.0 dB) | ok (8.736%) |
| 6 | Target level |  | excused (-240.0 dB) | ok (21.413%) |
| 7 | Sweep window |  | excused (-240.0 dB) | ok (20.039%) |
| 8 | Bypass |  | excused (-240.0 dB) | excused (19.963%) |
| 9 | Wet |  | excused (-240.0 dB) | excused (6.077%) |
| 10 | Delta |  | ok (-3.5 dB) | excused (18.771%) |
