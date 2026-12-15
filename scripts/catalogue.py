"""Fetch the two public catalogues used in /census and extract example systems."""

import csv
import hashlib
import io
from collections import Counter
from urllib.parse import urlencode
from urllib.request import urlopen

FIELDS = (
    "pl_name,hostname,sy_pnum,sy_snum,discoverymethod,pl_orbper,pl_orbperlim,"
    "pl_orbsmax,pl_orbsmaxlim,pl_rade,pl_radelim,pl_bmasse,pl_bmasselim,"
    "pl_bmassprov,pl_orbeccen,pl_orbeccenlim,st_teff,st_mass,st_met,pl_controv_flag"
)
QUERY = f"select {FIELDS} from ps where default_flag=1 order by pl_name"
ARCHIVE = "https://exoplanetarchive.ipac.caltech.edu/TAP/sync?"
CLS = (
    "https://vizier.cfa.harvard.edu/viz-bin/asu-tsv?"
    "-source=J/ApJS/255/8/table2&-out.all&-out.max=unlimited"
)
EXAMPLES = {"51 Peg", "HD 154345", "Kepler-11", "Kepler-138", "GJ 876", "TRAPPIST-1"}


def summarize(data, stars):
    rows = list(csv.DictReader(io.StringIO(data.decode())))
    print("NASA PS", len(rows), hashlib.sha256(data).hexdigest())
    assert len(rows) == len({r["pl_name"] for r in rows})
    good = [r for r in rows if r["pl_controv_flag"] == "0"]
    hosts = Counter(r["hostname"] for r in good)
    print("Unflagged", len(good), "hosts", len(hosts), "multiple", sum(n > 1 for n in hosts.values()))
    print("Discovery methods", Counter(r["discoverymethod"] for r in good))
    table = csv.DictReader(
        (s for s in stars.splitlines() if s and not s.startswith("#")), delimiter="\t"
    )
    masses = [float(r["Mass"]) for r in table if r["recno"].strip().isdigit()]
    print(
        "CLS stars",
        len(masses),
        "below 0.6",
        sum(m < 0.6 for m in masses),
        "outside simulated ranges",
        sum(not (0.20 <= m <= 0.55 or 0.70 <= m <= 1.35) for m in masses),
    )
    with open("static/data/exoplanet-reference.csv", "w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=FIELDS.split(","), lineterminator="\n")
        writer.writeheader()
        writer.writerows(r for r in good if r["hostname"] in EXAMPLES)


if __name__ == "__main__":
    with urlopen(ARCHIVE + urlencode({"query": QUERY, "format": "csv"}), timeout=90) as response:
        archive = response.read()
    with urlopen(CLS, timeout=90) as response:
        summarize(archive, response.read().decode())
