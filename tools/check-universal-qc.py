"""Independent hand-derived and samtools checks for synthetic universal QC."""
import argparse
from collections import Counter
import csv
import hashlib
import json
import math
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--samtools", action="store_true")
    args = parser.parse_args()
    for package in args.root.joinpath("exports").iterdir():
        report = json.loads((package / "report.json").read_text(encoding="utf-8"))
        sources = json.loads((package / "source-artifacts.json").read_text(encoding="utf-8"))
        assert (package / "report.json").read_bytes() in (package / "report.pdf").read_bytes()
        assert all(m["status"] == "not_evaluated" for m in report["metrics"])
        for source in sources:
            assert source["sha256"] == "sha256:" + hashlib.sha256((args.root / source["relative_path"]).read_bytes()).hexdigest()
            metrics = {m["metric_id"]: m["value"] for m in report["metrics"] if m["scope"]["id"] == source["artifact_id"]}
            profiles = {p["id"]: p for p in report["profiles"] if p["scope"]["id"] == source["artifact_id"]}
            if source["relative_path"].endswith((".bam", ".cram")):
                assert metrics["alignment.records.total"] == 8
                assert metrics["alignment.reads.primary"] == 6
                assert metrics["alignment.mapping_quality.unavailable"] == 1
                assert metrics["alignment.insert_size.median"] == 11
                assert math.isclose(metrics["alignment.soft_clipped.base_fraction"], 3 / 29)
                assert math.isclose(metrics["alignment.hard_clipped.read_fraction"], 1 / 5)
                assert math.isclose(metrics["coverage.depth.mean"], 18 / 35)
                assert math.isclose(metrics["coverage.breadth.ge_1"], 15 / 35)
                assert {p["x"]: p["value"] for p in profiles["coverage.depth.distribution"]["points"]} == {0: 20, 1: 12, 2: 3}
                assert {p["x"]: p["value"] for p in profiles["alignment.mapping_quality.distribution"]["points"]} == {0: 1, 10: 1, 20: 1, 60: 1}
            else:
                assert metrics["fastq.reads.total"] == 5
                assert metrics["fastq.sequence.unique_estimate"] == 3
                assert metrics["fastq.sequence_redundancy.fraction"] == 1 / 4
                assert metrics["fastq.adapter.panel_0.read_fraction"] == 2 / 5
                assert metrics["fastq.poly_g.tail_fraction"] == 1 / 4
                assert metrics["fastq.quality.low_tail_fraction"] == 1 / 2
                points = profiles["fastq.quality.cycle.mean"]["points"]
                assert points[0]["value"] == 15 and points[0]["observations"] == 4
                assert sum(p["value"] for p in profiles["fastq.kmer.distribution"]["points"]) == 19
        expected = [(p["id"], p["scope"]["id"], str(point["x"]), point["value"], str(point["observations"])) for p in report["profiles"] for point in p["points"]]
        for name, delimiter in [("profiles.csv", ","), ("profiles.tsv", "\t")]:
            with (package / name).open(encoding="utf-8", newline="") as handle:
                actual = [(row["profile_id"], row["artifact_id"], row["x"], float(row["value"]), row["observations"]) for row in csv.DictReader(handle, delimiter=delimiter)]
            assert actual == expected
    if args.samtools:
        bam = str(args.root / "input.bam")
        output = subprocess.check_output(["samtools", "depth", "-aa", "-G", "0xF04", "-q", "0", "-Q", "0", bam], text=True)
        histogram = Counter(int(line.split("\t")[2]) for line in output.splitlines())
        assert histogram == {0: 20, 1: 12, 2: 3}, histogram
        assert subprocess.check_output(["samtools", "view", "-c", "-F", "0x900", bam], text=True).strip() == "6"
        print("PASS: samtools reference-territory depths and primary count independently match.")
    print("PASS: hand-derived BAM/CRAM/FASTQ metrics, distributions, raw hashes, PDF attachment and CSV/TSV reconciliation.")


if __name__ == "__main__":
    main()
