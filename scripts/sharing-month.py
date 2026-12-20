#!/usr/bin/env python3
"""Generate the shared § 42c test months and their expected totals.

The file is the stack's common energy-sharing fixture: two plants settled in
contract order, three members, surplus, supplementary supply, truncation, a
negative reading clamped, the 25-hour day of October 2026, the 23-hour day of
March 2027 and one corrected delivery in October.

The expected totals are computed here with `fractions.Fraction`, without
metering, from the rules in the file's `rules` field. A program that computes
the file and disagrees with them has found a defect in one of the two.

    python3 scripts/sharing-month.py            # write tests/fixtures/sharing/month.json
    python3 scripts/sharing-month.py --check    # exit 1 if the file differs
"""

import json
import math
import sys
from datetime import date, datetime, timedelta, timezone
from fractions import Fraction
from pathlib import Path
from zoneinfo import ZoneInfo

OUT = Path(__file__).resolve().parent.parent / "tests" / "fixtures" / "sharing" / "month.json"
BERLIN = ZoneInfo("Europe/Berlin")
QUARTER = timedelta(minutes=15)
MILLION = 10**6

PLANT_A = "DE000123456789000000000000PV00001"
PLANT_B = "DE0001234567890000000000WIND00002"
M1, M2, M3 = (f"DE0001234567890000000000HAUS{n:05d}" for n in (1, 2, 3))
PLANTS = [
    {"melo": PLANT_A, "members": [M1, M2, M3], "key": {"type": "PROPORTIONAL"}},
    {"melo": PLANT_B, "members": [M2, M3], "key": {"type": "CONSTANT", "fractions": {M2: "0.4", M3: "0.5"}}},
]
RULES = (
    "Per quarter hour and plant, in the order of `plants`: pool = max(0, generation); a member's "
    "demand = max(0, consumption); open demand = demand minus the credits of earlier plants in the "
    "same quarter. PROPORTIONAL offers pool x open demand / sum of open demand, cut toward zero at "
    "six decimals (QUANTITY rounding); CONSTANT offers pool x fraction exactly. Credit = min(offer, "
    "open demand). Plant residual = pool - credits. A member's supplementary supply = demand - all "
    "credits. Totals are exact sums over the window. `first_delivery` replaces the named quarters "
    "of a member's consumption with the values delivered first; `expected_first` are the totals "
    "on that delivery, `expected` on the corrected one."
)


class Lcg:
    """A fixed pseudo-random sequence, so the file is reproducible byte for byte."""

    def __init__(self, seed):
        self.state = seed

    def next(self):
        self.state = (self.state * 6364136223846793005 + 1442695040888963407) % 2**64
        return (self.state >> 33) / 2**31


def kwh(value):
    """Round a float to whole Wh: the file holds kWh with three decimals."""
    return Fraction(round(value * 1000), 1000)


def text(value):
    """An exact decimal string for a fraction whose denominator divides a power of ten."""
    assert value.denominator in (1, 2, 4, 5, 8) or MILLION * 1000 % value.denominator == 0, value
    sign = "-" if value < 0 else ""
    value = abs(value)
    scale = 0
    while (value * 10**scale).denominator != 1:
        scale += 1
    digits = str((value * 10**scale).numerator).rjust(scale + 1, "0")
    if scale == 0:
        return sign + digits
    return f"{sign}{digits[:-scale]}.{digits[-scale:]}"


def quarters(first, last):
    start = datetime.combine(first, datetime.min.time(), BERLIN).astimezone(timezone.utc)
    end = datetime.combine(last + timedelta(days=1), datetime.min.time(), BERLIN).astimezone(timezone.utc)
    out, t = [], start
    while t < end:
        out.append(t)
        t += QUARTER
    return out


def profiles(first, last, seed):
    rng = Lcg(seed)
    slots = quarters(first, last)
    gen_a, gen_b, cons = [], [], {M1: [], M2: [], M3: []}
    wind, weather, day_seen = 1.5, 1.0, None
    for t in slots:
        local = t.astimezone(BERLIN)
        if local.date() != day_seen:
            day_seen, weather = local.date(), 0.25 + 0.75 * rng.next()
        hour = local.hour + local.minute / 60
        sun = max(0.0, math.sin(math.pi * (hour - 7.5) / 10.0))
        pv = 6.0 * weather * sun**1.5
        gen_a.append(kwh(pv) if pv > 0.0005 else Fraction(-2, 1000) if local.minute == 0 else Fraction(0))
        wind = min(4.0, max(0.0, wind + (rng.next() - 0.5) * 0.6))
        gen_b.append(kwh(wind))
        weekend = local.weekday() >= 5
        evening = 1.0 if 17 <= hour < 22 else 0.0
        cons[M1].append(kwh(0.08 + 0.25 * evening + 0.04 * rng.next()))
        bakery = 2.4 if 3 <= hour < 9 and local.weekday() != 6 else 0.3
        cons[M2].append(kwh(bakery + 0.2 * rng.next()))
        office = 1.6 if 8 <= hour < 18 and not weekend else 0.12
        cons[M3].append(kwh(office + 0.1 * rng.next()))
        # A Sunday quarter in which the office meter runs backwards: clamped to zero.
        if local.weekday() == 6 and local.hour == 13 and local.minute == 0:
            cons[M3][-1] = Fraction(-1, 1000)
    # Truncation: three equal demands sharing 1 kWh on the first Saturday, 12:00.
    for i, t in enumerate(slots):
        local = t.astimezone(BERLIN)
        if local.weekday() == 5 and local.day <= 7 and local.hour == 12 and local.minute == 0:
            gen_a[i], gen_b[i] = Fraction(1), Fraction(0)
            for m in cons:
                cons[m][i] = Fraction(2)
    return slots, gen_a, gen_b, cons


def settle(gen, cons, n):
    fractions = {m: Fraction(v) for m, v in PLANTS[1]["key"]["fractions"].items()}
    plants = {p["melo"]: {"generation": Fraction(0), "pool": Fraction(0), "allocated": Fraction(0),
                          "residual": Fraction(0), "credits": {m: Fraction(0) for m in p["members"]}}
              for p in PLANTS}
    members = {m: {"consumption": Fraction(0), "demand": Fraction(0), "allocated": Fraction(0),
                   "supplementary_supply": Fraction(0)} for m in cons}
    for i in range(n):
        demand = {m: max(Fraction(0), cons[m][i]) for m in cons}
        open_ = dict(demand)
        for plant in PLANTS:
            melo, roster = plant["melo"], plant["members"]
            pool = max(Fraction(0), gen[melo][i])
            if plant["key"]["type"] == "PROPORTIONAL":
                total = sum(open_[m] for m in roster)
                offers = {m: (Fraction(math.floor(pool * open_[m] * MILLION / total), MILLION) if total else Fraction(0))
                          for m in roster}
            else:
                offers = {m: pool * fractions[m] for m in roster}
            credits = {m: min(offers[m], open_[m]) for m in roster}
            row = plants[melo]
            row["generation"] += gen[melo][i]
            row["pool"] += pool
            row["allocated"] += sum(credits.values())
            row["residual"] += pool - sum(credits.values())
            for m, c in credits.items():
                row["credits"][m] += c
                open_[m] -= c
        for m in cons:
            members[m]["consumption"] += cons[m][i]
            members[m]["demand"] += demand[m]
            members[m]["allocated"] += demand[m] - open_[m]
            members[m]["supplementary_supply"] += open_[m]
    community = {k: sum(p[k] for p in plants.values()) for k in ("pool", "allocated", "residual")}
    as_text = lambda d: {k: (as_text(v) if isinstance(v, dict) else text(v)) for k, v in d.items()}
    return {**as_text(community), "plants": as_text(plants), "members": as_text(members)}


def month(first, last, seed, correction=None):
    slots, gen_a, gen_b, cons = profiles(first, last, seed)
    gen = {PLANT_A: gen_a, PLANT_B: gen_b}
    entry = {
        "period": {"from": first.isoformat(), "to": last.isoformat(), "zone": "Europe/Berlin"},
        "from": slots[0].strftime("%Y-%m-%dT%H:%M:%SZ"),
        "to": (slots[-1] + QUARTER).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "step_minutes": 15,
        "quarters": len(slots),
        "generation": {m: [text(v) for v in values] for m, values in gen.items()},
        "consumption": {m: [text(v) for v in values] for m, values in cons.items()},
    }
    if correction:
        member, day, hours = correction
        start = datetime.combine(day, datetime.min.time(), BERLIN).replace(hour=hours[0]).astimezone(timezone.utc)
        index = slots.index(start)
        count = (hours[1] - hours[0]) * 4
        first_values = [Fraction(150, 1000)] * count
        entry["first_delivery"] = [{"member": member, "index": index, "values": [text(v) for v in first_values]}]
        delivered = {m: list(v) for m, v in cons.items()}
        delivered[member][index:index + count] = first_values
        entry["expected_first"] = settle(gen, delivered, len(slots))
    entry["expected"] = settle(gen, cons, len(slots))
    return entry


def build():
    return {
        "about": "The shared § 42c test months: two plants in contract order, three members, "
                 "surplus, supplementary supply, truncation, clamped readings, both DST days "
                 "and one corrected delivery. Values in kWh per quarter hour.",
        "rules": RULES,
        "rounding": "QUANTITY",
        "plants": PLANTS,
        "members": [M1, M2, M3],
        "months": [
            month(date(2026, 10, 1), date(2026, 10, 31), 2026_10, correction=(M1, date(2026, 10, 14), (8, 14))),
            month(date(2027, 3, 1), date(2027, 3, 31), 2027_03),
        ],
    }


def main():
    rendered = json.dumps(build(), ensure_ascii=False, separators=(",", ":")) + "\n"
    if "--check" in sys.argv[1:]:
        if OUT.read_text(encoding="utf-8") != rendered:
            print(f"{OUT} differs from the generator", file=sys.stderr)
            return 1
        print(f"{OUT}: reproduced")
        return 0
    OUT.write_text(rendered, encoding="utf-8")
    print(f"wrote {OUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
