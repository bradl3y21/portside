"""Render a Markdown table from a team_eval JSON result file."""

import json
import sys
from pathlib import Path


def main(path: str) -> None:
    data = json.loads(Path(path).read_text(encoding="utf-8"))
    rows = data.get("tasks", data if isinstance(data, list) else [])
    print("| Task | Team | Team s | Hidden | Baseline | Baseline s |")
    print("| --- | --- | ---: | --- | --- | ---: |")
    team_pass = 0
    baseline_pass = 0
    baseline_seen = 0
    for row in rows:
        task = row.get("task", "?")
        team = row.get("team") or {}
        base = row.get("baseline") or {}
        team_ok = bool(team.get("ok"))
        hidden = bool((team.get("hidden") or {}).get("ok"))
        team_pass += int(team_ok)
        if base:
            baseline_seen += 1
            baseline_pass += int(bool(base.get("ok")))
        print(
            "| `{}` | {} | {} | {} | {} | {} |".format(
                task,
                "PASS" if team_ok else "FAIL",
                team.get("seconds", "-"),
                "PASS" if hidden else "FAIL",
                ("PASS" if base.get("ok") else "FAIL") if base else "-",
                base.get("seconds", "-") if base else "-",
            )
        )
    print()
    print(
        "Team: **{}/{}**. Baseline: **{}/{}**.".format(
            team_pass, len(rows), baseline_pass, baseline_seen
        )
    )
    note = data.get("context_note")
    if note:
        print("Context: {}.".format(note))


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "tools/team_eval_20.json")
