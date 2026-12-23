"""Rebuild the web timezone table from system tzdata with Python 3.9+."""
from datetime import datetime, timezone
from pathlib import Path
import re
from zoneinfo import ZoneInfo

root = Path(__file__).resolve().parents[1]
source = (root / "src/models/user_prefs.rs").read_text()
zones = re.findall(r'"([A-Za-z_/]+)"', source.split("CURATED_TIMEZONES:")[1].split("];")[0])
end = int(datetime(2101, 1, 1, tzinfo=timezone.utc).timestamp())


def offset(ts, zone):
    return int(datetime.fromtimestamp(ts, zone).utcoffset().total_seconds())


# Curated zones have no two transitions within a day since the Unix epoch.
with (root / "assets/timezones.txt").open("w", encoding="ascii") as output:
    for name in zones:
        zone = ZoneInfo(name)
        previous = offset(0, zone)
        print(name, f"0:{previous}", file=output, end="")
        for day in range(86400, end, 86400):
            current = offset(day, zone)
            if current != previous:
                lo, hi = day - 86400, day
                while hi - lo > 1:
                    mid = (lo + hi) // 2
                    if offset(mid, zone) == previous:
                        lo = mid
                    else:
                        hi = mid
                print(f" {hi}:{current}", file=output, end="")
                previous = current
        print(file=output)
