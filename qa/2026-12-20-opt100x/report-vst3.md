# Plugin QA: VST3: RadarVU (OpenGrid)

| Check | Status | Detail |
|---|---|---|
| loads | PASS | VST3: RadarVU (OpenGrid), 12 parameters |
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
| 1 | Reference level |  | excused (-240.0 dB) | ok (21.540%) |
| 2 | Target level |  | excused (-240.0 dB) | ok (5.917%) |
| 3 | True-peak ceiling |  | excused (-240.0 dB) | ok (21.978%) |
| 4 | Sweep window |  | excused (-240.0 dB) | ok (20.541%) |
| 5 | Display mode |  | excused (-240.0 dB) | ok (24.882%) |
| 6 | Radar resolution |  | excused (-240.0 dB) | ok (20.300%) |
| 7 | Colour skin |  | excused (-240.0 dB) | ok (30.665%) |
| 8 | Bypass |  | excused (-240.0 dB) | excused (22.108%) |
| 9 | Bypass |  | excused (-240.0 dB) | excused (4.596%) |
| 10 | Wet |  | excused (-240.0 dB) | excused (22.132%) |
| 11 | Delta |  | ok (-3.5 dB) | excused (21.831%) |
