#!/usr/bin/env python3
"""Read-only update monitor for Secure ZombieBuddy.

Compares public Project Zomboid branch Build IDs and Viewpoint/MooGL Workshop metadata
against the checked-in maintenance-state.json snapshot, and reports dependency
versions and OSV advisories. Never downloads game files, writes to GitHub,
creates issues, promotes a baseline, or tracks upstream ZombieBuddy releases.
"""
import argparse
import json
import pathlib
import re
import time
import urllib.parse
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
STATE = ROOT / "maintenance-state.json"
UA = {"User-Agent": "secure-zombie-buddy-watcher/0.3"}

GAME_APP_ID = "108600"
VIEWPOINT_ITEM_ID = "3809306528"
MOOGL_ITEM_ID = "3854597699"
STATE_SCHEMA = "szb-maintenance-state/v1"

DEPENDENCIES = {
    "mxc-sdk": {"ecosystem": "crates.io", "package": "mxc-sdk"},
    "yara-x": {"ecosystem": "crates.io", "package": "yara-x"},
    "zip": {"ecosystem": "crates.io", "package": "zip"},
    "byte-buddy": {"ecosystem": "Maven", "package": "net.bytebuddy:byte-buddy"},
    "asm-tree": {"ecosystem": "Maven", "package": "org.ow2.asm:asm-tree"},
    "gson": {"ecosystem": "Maven", "package": "com.google.code.gson:gson"},
    "bouncycastle": {"ecosystem": "Maven", "package": "org.bouncycastle:bcprov-jdk18on"},
}


class StateError(ValueError):
    pass


def fetch(
    url: str,
    timeout: int = 25,
    data: bytes | None = None,
    headers: dict[str, str] | None = None,
) -> bytes:
    request_headers = dict(UA)
    if headers:
        request_headers.update(headers)
    req = urllib.request.Request(url, data=data, headers=request_headers)
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return resp.read()


def fetch_json(url: str, payload: dict | None = None, timeout: int = 25):
    if payload is not None:
        raw = fetch(
            url,
            timeout=timeout,
            data=json.dumps(payload).encode("utf-8"),
            headers={"Content-Type": "application/json"},
        )
    else:
        raw = fetch(url, timeout=timeout)
    return json.loads(raw.decode("utf-8"))


def latest_maven(group_path: str, artifact: str) -> str | None:
    xml = fetch(
        f"https://repo1.maven.org/maven2/{group_path}/{artifact}/maven-metadata.xml"
    ).decode("utf-8", "replace")
    release = re.search(r"<release>([^<]+)</release>", xml)
    if release:
        candidate = release.group(1).strip()
        if re.fullmatch(r"\d+(\.\d+)+", candidate):
            return candidate
    versions = [v.strip() for v in re.findall(r"<version>([^<]+)</version>", xml)]
    stable = [v for v in versions if re.fullmatch(r"\d+(\.\d+)+", v)]
    candidates = stable or versions
    return candidates[-1] if candidates else None


def latest_crate(name: str) -> str:
    data = fetch_json(f"https://crates.io/api/v1/crates/{name}")
    version = data.get("crate", {}).get("max_version")
    if not version:
        raise ValueError(f"crate {name} missing max_version")
    return version


def latest_game_branches() -> dict[str, int]:
    data = fetch_json(f"https://api.steamcmd.net/v1/info/{GAME_APP_ID}")
    branches = data["data"][GAME_APP_ID]["depots"]["branches"]
    result = {}
    for name, info in branches.items():
        if not isinstance(info, dict) or info.get("buildid") is None:
            continue
        try:
            result[str(name)] = int(info["buildid"])
        except (TypeError, ValueError):
            continue
    if not result:
        raise ValueError("no public branch Build IDs returned")
    return dict(sorted(result.items()))


def workshop_updated(item_id: str = VIEWPOINT_ITEM_ID) -> int:
    body = f"itemcount=1&publishedfileids[0]={urllib.parse.quote(item_id)}".encode()
    raw = fetch(
        "https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/",
        data=body,
        headers={"Content-Type": "application/x-www-form-urlencoded"},
    )
    data = json.loads(raw.decode("utf-8"))
    details = data.get("response", {}).get("publishedfiledetails", [])
    if not details or details[0].get("time_updated") is None:
        raise ValueError(f"Workshop item {item_id} metadata missing time_updated")
    return int(details[0]["time_updated"])


def osv_advisories(package: str, ecosystem: str, version: str) -> list[dict]:
    data = fetch_json(
        "https://api.osv.dev/v1/query",
        payload={
            "package": {"name": package, "ecosystem": ecosystem},
            "version": version,
        },
    )
    result = []
    for vuln in data.get("vulns", []) or []:
        if vuln.get("id"):
            result.append(
                {
                    "id": vuln["id"],
                    "summary": vuln.get("summary") or "",
                    "aliases": sorted(vuln.get("aliases") or []),
                }
            )
    return sorted(result, key=lambda item: item["id"])


def current_versions(root: pathlib.Path = ROOT) -> dict:
    cargo = (root / "runtime" / "Cargo.toml").read_text(encoding="utf-8")
    gradle = (root / "java" / "build.gradle").read_text(encoding="utf-8")

    def cargo_pin(name: str) -> str | None:
        match = re.search(rf'^{re.escape(name)}\s*=\s*"=?([^"]+)"', cargo, re.M)
        return match.group(1) if match else None

    def cargo_inline_version(name: str) -> str | None:
        table = re.search(rf'^{re.escape(name)}\s*=\s*\{{([^}}]*)\}}', cargo, re.M)
        if not table:
            return None
        version = re.search(r'\bversion\s*=\s*"([^"]+)"', table.group(1))
        return version.group(1) if version else None

    def gradle_dep(group_artifact: str) -> str | None:
        match = re.search(rf"{re.escape(group_artifact)}:([0-9][^'\"\s]*)", gradle)
        return match.group(1) if match else None

    return {
        "mxc-sdk": cargo_pin("mxc-sdk"),
        "yara-x": cargo_pin("yara-x"),
        "zip": cargo_inline_version("zip"),
        "byte-buddy": gradle_dep("net.bytebuddy:byte-buddy"),
        "asm-tree": gradle_dep("org.ow2.asm:asm-tree"),
        "gson": gradle_dep("com.google.code.gson:gson"),
        "bouncycastle": gradle_dep("org.bouncycastle:bcprov-jdk18on"),
    }


def load_state(path: pathlib.Path) -> dict:
    if not path.is_file():
        raise StateError(f"missing state file: {path}")
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise StateError(f"invalid state JSON: {exc}") from exc
    if not isinstance(data, dict) or data.get("schema") != STATE_SCHEMA:
        raise StateError(f"unsupported or missing schema (expected {STATE_SCHEMA})")
    branches = data.get("game_branches")
    if not isinstance(branches, dict) or not branches:
        raise StateError("game_branches must be a non-empty object")
    parsed_branches = {}
    for name, info in branches.items():
        if not isinstance(info, dict):
            raise StateError(f"game_branches.{name} must be an object")
        buildid = info.get("buildid")
        if not isinstance(buildid, int) or isinstance(buildid, bool):
            raise StateError(f"game_branches.{name}.buildid must be an integer")
        parsed_branches[str(name)] = buildid
    timestamps = {}
    for field in ("viewpoint_updated", "moogl_updated"):
        value = data.get(field)
        if not isinstance(value, int) or isinstance(value, bool):
            raise StateError(f"{field} must be an integer")
        timestamps[field] = value
    return {
        "game_branches": parsed_branches,
        "viewpoint_updated": timestamps["viewpoint_updated"],
        "moogl_updated": timestamps["moogl_updated"],
    }


def compute_changes(state: dict, snapshot: dict) -> list[dict]:
    changes = []
    old_branches = state["game_branches"]
    new_branches = snapshot["game_branches"]
    for name in sorted(set(new_branches) - set(old_branches)):
        changes.append(
            {"name": "game_branch_added", "branch": name, "buildid": new_branches[name]}
        )
    for name in sorted(set(old_branches) - set(new_branches)):
        changes.append(
            {"name": "game_branch_removed", "branch": name, "buildid": old_branches[name]}
        )
    for name in sorted(set(old_branches) & set(new_branches)):
        if old_branches[name] != new_branches[name]:
            changes.append(
                {
                    "name": "game_branch_changed",
                    "branch": name,
                    "current": old_branches[name],
                    "latest": new_branches[name],
                }
            )
    for field, name in (
        ("viewpoint_updated", "viewpoint_updated"),
        ("moogl_updated", "moogl_updated"),
    ):
        if state[field] != snapshot[field]:
            changes.append(
                {
                    "name": name,
                    "current": state[field],
                    "latest": snapshot[field],
                }
            )
    return changes


def write_summary(path: pathlib.Path, output: dict) -> None:
    lines = ["## Secure ZombieBuddy maintenance monitor", ""]
    if output["changes"]:
        lines.append(
            "**Re-verification required:** game/Viewpoint/MooGL metadata changed. "
            "Re-verify current binaries on a licensed environment before updating "
            "`maintenance-state.json`; the baseline was not promoted."
        )
        lines.append("")
        for change in output["changes"]:
            if change["name"] == "game_branch_added":
                lines.append(f"- added branch `{change['branch']}`: Build ID {change['buildid']}")
            elif change["name"] == "game_branch_removed":
                lines.append(f"- removed branch `{change['branch']}`: previous Build ID {change['buildid']}")
            elif change["name"] == "game_branch_changed":
                lines.append(
                    f"- branch `{change['branch']}`: Build ID {change['current']} -> {change['latest']}"
                )
            elif change["name"] == "viewpoint_updated":
                lines.append(
                    f"- Viewpoint Workshop updated: {change['current']} -> {change['latest']}"
                )
            elif change["name"] == "moogl_updated":
                lines.append(
                    f"- MooGL Workshop updated: {change['current']} -> {change['latest']}"
                )
    else:
        lines.append("No game/Viewpoint/MooGL baseline changes detected.")
    advisories = output["dependencies"]["advisories"]
    if advisories:
        lines.append("")
        lines.append("**Advisories found:** " + ", ".join(a["name"] for a in advisories))
    if output["errors"]:
        lines.append("")
        lines.append("**Errors:**")
        for error in output["errors"]:
            lines.append(f"- {error}")
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def collect(now: int, state_path: pathlib.Path = STATE) -> dict:
    errors = []
    state = None
    try:
        state = load_state(state_path)
    except StateError as exc:
        errors.append(f"state: {exc}")

    game_branches = None
    try:
        game_branches = latest_game_branches()
    except Exception as exc:
        errors.append(f"game_branches: {exc}")

    viewpoint_updated = None
    try:
        viewpoint_updated = workshop_updated(VIEWPOINT_ITEM_ID)
    except Exception as exc:
        errors.append(f"viewpoint_updated: {exc}")

    moogl_updated = None
    try:
        moogl_updated = workshop_updated(MOOGL_ITEM_ID)
    except Exception as exc:
        errors.append(f"moogl_updated: {exc}")

    latest_deps = {}
    probes = {
        "mxc-sdk": lambda: latest_crate("mxc-sdk"),
        "yara-x": lambda: latest_crate("yara-x"),
        "zip": lambda: latest_crate("zip"),
        "byte-buddy": lambda: latest_maven("net/bytebuddy", "byte-buddy"),
        "asm-tree": lambda: latest_maven("org/ow2/asm", "asm-tree"),
        "gson": lambda: latest_maven("com/google/code/gson", "gson"),
        "bouncycastle": lambda: latest_maven("org/bouncycastle", "bcprov-jdk18on"),
    }
    for name, fn in probes.items():
        try:
            value = fn()
            if not value:
                raise ValueError("missing latest version")
            latest_deps[name] = value
        except Exception as exc:
            errors.append(f"{name}: {exc}")
            latest_deps[name] = None

    current = current_versions()
    for name in DEPENDENCIES:
        if not current.get(name):
            errors.append(f"{name}: missing direct version pin")
    outdated = []
    for name, cur in current.items():
        new = latest_deps.get(name)
        if cur and new and cur != new:
            outdated.append({"name": name, "current": cur, "latest": new})

    advisories = []
    for name, cur in current.items():
        if not cur or name not in DEPENDENCIES:
            continue
        meta = DEPENDENCIES[name]
        try:
            vulns = osv_advisories(meta["package"], meta["ecosystem"], cur)
        except Exception as exc:
            errors.append(f"osv:{name}: {exc}")
            continue
        if vulns:
            advisories.append({"name": name, "version": cur, "vulns": vulns})

    changes = []
    if (
        state is not None
        and game_branches is not None
        and viewpoint_updated is not None
        and moogl_updated is not None
    ):
        changes = compute_changes(
            state,
            {
                "game_branches": game_branches,
                "viewpoint_updated": viewpoint_updated,
                "moogl_updated": moogl_updated,
            },
        )

    return {
        "schema": "szb-updates/v3",
        "checked_at_unix": int(now),
        "state_schema": STATE_SCHEMA,
        "game_branches": game_branches,
        "viewpoint_updated": viewpoint_updated,
        "moogl_updated": moogl_updated,
        "dependencies": {
            "current": current,
            "latest": latest_deps,
            "outdated": outdated,
            "advisories": advisories,
        },
        "changes": changes,
        "reverify_required": bool(changes),
        "errors": errors,
        "notes": [
            "Dependency updates are handled by Renovate; this report is read-only.",
            "Project Zomboid/Viewpoint/MooGL changes require a licensed local/self-hosted run for T3/T4 validation.",
            "The checked-in maintenance-state.json baseline is never promoted automatically.",
            "This watcher never downloads game files, never creates issues, and never tracks upstream ZombieBuddy releases.",
        ],
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", default="updates.json")
    parser.add_argument("--state", default=str(STATE))
    parser.add_argument("--summary")
    args = parser.parse_args(argv)

    output = collect(now=int(time.time()), state_path=pathlib.Path(args.state))
    if args.out != "-":
        pathlib.Path(args.out).write_text(
            json.dumps(output, indent=2) + "\n", encoding="utf-8"
        )
    if args.summary:
        write_summary(pathlib.Path(args.summary), output)
    print(json.dumps(output, indent=2))
    return (
        1
        if output["changes"]
        or output["errors"]
        or output["dependencies"]["advisories"]
        else 0
    )


if __name__ == "__main__":
    raise SystemExit(main())
