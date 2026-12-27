"""Aggregate independent process runs, retaining each metric's original denominator."""

import csv
import re
import statistics
import sys
from collections import defaultdict
from pathlib import Path


def summarize(directory: Path):
    times = defaultdict(list)
    for side in ("before", "after"):
        for reverse in ("true", "false"):
            for run in range(1, 4):
                path = directory / f"{side}-{reverse}-{run}.log"
                log = path.read_text()
                matches = re.findall(r"([\w-]+) n=(\d+) median_ns=(\d+) p95_ns=(\d+)", log)
                if len(matches) != 4 or "OK (1 test)" not in log:
                    raise ValueError(f"Incomplete benchmark: {path}")
                for label, count, median, p95 in matches:
                    times[label, count, "median", side].append(int(median))
                    times[label, count, "p95", side].append(int(p95))

    rows = sorted({(label, count, metric) for label, count, metric, _ in times})
    if len(rows) != 8 or any(len(values) != 6 for values in times.values()):
        raise ValueError("Different workloads or sample counts across runs")
    output = csv.writer(sys.stdout, lineterminator="\n")
    output.writerow(["workload", "samples_per_run", "statistic", "before_ns", "after_ns", "reduction_pct"])
    for row in rows:
        before, after = (statistics.median(times[*row, side]) for side in ("before", "after"))
        output.writerow([*row, before, after, round(100 * (1 - after / before), 1)])


if __name__ == "__main__":
    summarize(Path(sys.argv[1]))
