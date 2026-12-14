"""Reproduce the two 17_22 source contacts under the bundle's candidate policy."""

import argparse
import hashlib
import json
import re
import struct
from fractions import Fraction as F
from pathlib import Path


def require(condition, message):
    if not condition:
        raise ValueError(message)


def load_faces(bundle, *, world_f32=False):
    manifest = json.loads((bundle / "manifest.json").read_bytes())

    def read(name):
        data = (bundle / name).read_bytes()
        require(hashlib.sha256(data).hexdigest() == manifest["files"][name]["sha256"], name)
        obj = json.loads(data)
        require(obj["sourceSha256"] == manifest["sourceSha256"], "Source mismatch")
        return {b["ref"]: b for b in obj["brushes"]}, obj

    source, editable = read("editable.json")
    candidate, policy = read("candidate.json")
    require(editable["coordinateSystem"] == "UE source units", "Unknown units")
    require(policy["policy"]["pivot"] == "location-minus-prepivot" and
            policy["policy"]["rotation"] == "assume-zero", "Unexpected transform policy")
    result = {}
    for ref in (151, 299, 272, 309, 338, 237):
        brush = source[ref]
        props = brush["sourceProperties"]
        operation = "union" if ref in (151, 299) else "subtract"
        require(candidate[ref]["operation"] == operation, f"Unexpected operation {ref}")
        require(props["rotation"] is None, f"Rotation {ref}")
        for key in ("mainScale", "postScale"):
            require(props[key]["scale"] == [1, 1, 1] and props[key]["shearRate"] == 0,
                    f"Scale or shear {ref}")
        # JSON numbers round-trip the binary source. Convert before subtracting.
        translation = [F(x) - F(y) for x, y in zip(props["location"], props["prePivot"])]
        require(candidate[ref]["affine"] == [1,0,0,0,1,0,0,0,1] + translation,
                f"Affine mismatch {ref}")
        def regional(v):
            world = [F(x) + y for x, y in zip(v, translation)]
            if world_f32:
                world = [F(x) for x in struct.unpack("<3f", struct.pack("<3f", *world))]
            return tuple(x - F(y) for x, y in zip(world, policy["origin"]))

        result[ref] = [[regional(v)
                        for v in face["vertices"]] for face in brush["polygons"]]
    return result


def edges(face):
    return zip(face, face[1:] + face[:1])


def common_line(faces):
    """Intersect the X-parallel edges of all four incident source polygons."""
    lines = []
    for face in faces:
        lines.append([(a[1:], min(a[0], b[0]), max(a[0], b[0]))
                      for a, b in edges(face) if a[1:] == b[1:] and a != b])
    matches = []
    for yz, left, right in lines[0]:
        for group in lines[1:]:
            candidates = [(a, b) for line, a, b in group if line == yz]
            if len(candidates) != 1:
                break
            a, b = candidates[0]
            left, right = max(left, a), min(right, b)
        else:
            if left < right:
                matches.append((left, right, *yz))
    require(len(matches) == 1, "Expected one common source segment")
    return matches[0]


def section(face, value, axis):
    """Exact interior slice through a horizontal face, away from its corners."""
    hits = []
    for a, b in edges(face):
        require(a[axis] != value, "Slice through corner")
        if (a[axis] < value) != (b[axis] < value):
            t = (value - a[axis]) / (b[axis] - a[axis])
            hits.append(a[1-axis] + t * (b[1-axis] - a[1-axis]))
    require(len(hits) == 2, "Expected a single interval")
    return sorted(hits)


def side_gap(first, second):
    """Horizontal separation at the common top and bottom of two linear sides."""
    heights = sorted({v[2] for v in first})
    require(len(heights) == 2 and heights == sorted({v[2] for v in second}),
            "Expected common side heights")
    gaps = []
    for z in heights:
        rows = [[p for p in face if p[2] == z] for face in (first, second)]
        require(all(len(row) == 2 and row[0][1] == row[1][1] for row in rows),
                "Expected two X-parallel sides")
        require(max(min(p[0] for p in row) for row in rows) <
                min(max(p[0] for p in row) for row in rows), "No side overlap")
        gaps.append(rows[1][0][1] - rows[0][0][1])
    return tuple(gaps)


def compare_world_rounding(exact, rounded, expected):
    left, right, y, z = expected[(272, 309)]
    for label, faces in (("source", exact), ("world f32", rounded)):
        bottom, top = side_gap(faces[151][3], faces[299][3])
        floor = faces[237][5]
        require(all(v[2] == z and not left <= v[0] <= right for v in floor),
                "Unexpected floor profile")
        gaps = [section(floor, x, 0)[0] - y for x in (left, right)]
        print(f"{label}: 151/299 bottom {bottom}, top {top} UE; "
              f"237 gap over original contact [{float(min(gaps)):.12g}, {float(max(gaps)):.12g}] UE")


def calculate(faces):
    union = common_line([faces[r][i] for r in (151, 299) for i in (3, 4)])
    left, right, y, z = common_line([faces[272][0], faces[272][4],
                                    faces[309][2], faces[309][5]])
    cap = faces[338][4]
    floor = faces[237][5]
    require(all(v[2] == z for v in cap + floor), "Unexpected cutting planes")
    start, end = section(cap, y, 1)
    require(left < start < right <= end, "338 does not clip the right end")
    require(not any(left <= v[0] <= start for v in floor), "237 changes edge")
    gap = min(section(floor, x, 0)[0] - y for x in (left, start))
    require(gap > 0, "237 reaches the contact")
    print(f"272/309 before clipping {float(right-left):.12g} UE, 237 gap {float(gap):.12g} UE")
    return {(151, 299): union, (272, 309): (left, start, y, z)}


def verify_log(expected, data):
    log = data.decode("utf-16" if data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig")
    spans = {}
    for line in log.splitlines():
        if not line.startswith("rebuilt repeated direction:"):
            continue
        start, end = [json.loads(v) for v in re.findall(r"\[[^]]+\]", line)[:2]]
        owners = tuple(sorted(set(map(int, re.findall(r"\((\d+), \d+\)", line)))))
        require(owners in expected and start[1:] == end[1:], "Unexpected contact")
        _, _, y, z = expected[owners]
        require(start[1:] == [float(z/100), float(y/100)], "Wrong contact line")
        require(start[0] != end[0], "Empty segment")
        spans.setdefault(owners, []).append((start[0], end[0]))
    for owners, (left, right, _, _) in expected.items():
        segments = spans.get(owners, [])
        forward = sorted((a, b) for a, b in segments if a < b)
        reverse = sorted((b, a) for a, b in segments if a > b)
        require(forward and forward == reverse, f"Missing direction {owners}")
        cursor = float(left/100)
        for a, b in forward:
            require(cursor == a, f"Gap or overlap {owners}")
            cursor = b
        require(cursor == float(right/100), f"Wrong endpoint {owners}")
        print(f"{owners}: matched {len(forward)} segments, {float((right-left)/100):.15g} m")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("log", type=Path)
    args = parser.parse_args()
    exact = load_faces(args.bundle)
    expected = calculate(exact)
    verify_log(expected, args.log.read_bytes())
    compare_world_rounding(exact, load_faces(args.bundle, world_f32=True), expected)
