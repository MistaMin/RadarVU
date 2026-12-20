# Plugin QA: VST3: RadarVU (OpenGrid)

| Check | Status | Detail |
|---|---|---|
| loads | PASS | VST3: RadarVU (OpenGrid), 12 parameters |
| finite output | PASS | peak -3.5 dBFS |
| not silent | PASS | rms -14.9 dBFS |
| deterministic render | PASS | repeat differs by -240.0 dB |
| editor opens | PASS | 1100x613, 26.4% animates by itself |
| every parameter changes the sound | PASS |  |
| every parameter is shown in the GUI | PASS |  |
| state survives save and reopen | PASS |  |
| editor reopens | PASS | 5 close/open cycles |

| # | Parameter | Context | Audio | Visual |
|---|---|---|---|---|
| 0 | Meter type |  | excused (-240.0 dB) | ok (17.813%) |
| 1 | Reference level |  | excused (-240.0 dB) | ok (18.524%) |
| 2 | Target level |  | excused (-240.0 dB) | ok (3.484%) |
| 3 | True-peak ceiling |  | excused (-240.0 dB) | ok (18.626%) |
| 4 | Sweep window |  | excused (-240.0 dB) | ok (17.838%) |
| 5 | Display mode |  | excused (-240.0 dB) | ok (18.617%) |
| 6 | Radar resolution |  | excused (-240.0 dB) | ok (17.763%) |
| 7 | Colour skin |  | excused (-240.0 dB) | ok (20.318%) |
| 8 | Bypass |  | excused (-240.0 dB) | excused (18.627%) |
| 9 | Bypass |  | excused (-240.0 dB) | excused (2.808%) |
| 10 | Wet |  | excused (-240.0 dB) | excused (18.628%) |
| 11 | Delta |  | ok (-3.5 dB) | excused (18.416%) |
