"""Check links between mobile artifacts, then record only hashes and warnings."""
import argparse
from hashlib import sha256
import json
from pathlib import Path

from qualify_mobile import CASES, SIMULATORS, TEMPLATES, checksums, sha, verify

ROOT = Path(__file__).resolve().parents[3]


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def read(path):
    return json.loads(path.read_text(encoding="utf8"))


def record(projects, proofs):
    results = read(projects / "report.json")
    tex = read(proofs / "report.json")
    verify(tex["worker"] == digest(ROOT / "apps/editor/web/tex-worker.js"), "TeX worker changed")
    verify(tex["bridge"] == digest(ROOT / "apps/ios/Notum/TeXBridge.js"), "Mobile bridge changed")
    entries = {name + suffix for name in TEMPLATES for suffix in ("", "-edited")}
    record = {key: tex[key] for key in ("worker", "bridge", "kit")}
    record["targets"] = []
    record["proofs"] = {}
    workflows = {}
    for target in ("android", *SIMULATORS):
        outcomes = tex["targets"].get(target, {})
        if target in tex["targets"]:
            verify(set(outcomes) == entries, f"{target} did not finish all TeX proofs")
            record["targets"].append(target)
        for name in sorted(outcomes):
            trial = outcomes[name]
            if not name.endswith("-edited"):
                archive = projects / target / "paper" / (name + ".zip")
                verify(trial["zip"] == digest(archive), f"Different {target} archive for {name}")
            verify(trial["pdf"] == digest(proofs / target / (name + ".pdf")), "Proof changed")
            existing = record["proofs"].setdefault(name, trial)
            verify(trial == existing, f"Proof hashes or warnings differ for {target} {name}")
        expected = set(CASES)
        expected.update({"from_iphone", "from_ipad"} if target == "android" else {"from_android"})
        verify(set(results[target]) == expected, f"Missing {target} workflow")
        for workflow in sorted(expected):
            reference = "exchange" if workflow.startswith("from_") else workflow
            directory = "exchange" if workflow == "from_android" else workflow
            files = checksums(projects / target / directory)
            verify(files == checksums(projects / "reference" / reference), f"{workflow} changed")
            entry = results[target][workflow]
            verify(len(files) == entry["files"] and sha(json.dumps(files, sort_keys=True).encode()) == entry["sha256"],
                   f"{target} results differ for {workflow}")
            summary = workflows.setdefault(reference, dict(entry, targets=[]))
            summary["targets"].append(f"{target}/{workflow}")
    verify(set(record["targets"]) == set(tex["targets"]) and record["targets"], "Missing or unknown TeX target")
    builds = {key: value for key, value in results.items() if key not in ("android", *SIMULATORS)}
    builds["workflows"] = workflows
    return builds, record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("projects", type=Path)
    parser.add_argument("proofs", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    builds, proofs = record(args.projects, args.proofs)
    args.destination.mkdir(parents=True, exist_ok=False)
    for name, values in [("projects", builds), ("tex", proofs)]:
        (args.destination / (name + ".json")).write_text(
            json.dumps(values, sort_keys=True, indent=2, ensure_ascii=False) + "\n", encoding="utf8")


if __name__ == "__main__":
    main()
