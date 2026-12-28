#!/usr/bin/env python3
"""Make core/src/fw/camera/tags.rs out of AOSP's camera_metadata_tags.h.

    tools/camtags.py system/media/camera/include/system/camera_metadata_tags.h > core/src/fw/camera/tags.rs

The header belongs to AOSP (Apache-2.0, see NOTICE). CameraMetadataNative looks tags up by
their names, and Camera2 asks what type a tag has, so both tables come from that one file.
"""
import re, sys

TYPE = {"byte": 0, "enum": 0, "int32": 1, "float": 2, "int64": 3, "double": 4, "rational": 5}

def main(path):
    h = open(path, encoding="utf-8").read()
    m = re.search(r"typedef enum camera_metadata_section \{(.*?)\} camera_metadata_section_t;", h, re.S)
    secs = [l.split("//")[0].strip().rstrip(",") for l in m.group(1).splitlines() if l.strip() and not l.strip().startswith("//")]
    secs = [s for s in secs if s.startswith("ANDROID_") and not s.endswith("_COUNT")]
    m = re.search(r"typedef enum camera_metadata_tag \{(.*?)\} camera_metadata_tag_t;", h, re.S)
    body = m.group(1)
    names = list(re.finditer(r"\b(ANDROID_[A-Z0-9_]+)\b", body))
    comments = [(x.start(), x.end(), x.group(0)) for x in re.finditer(r"//[^\n]*", body)]
    entries = []
    for i, nm in enumerate(names):
        name = nm.group(1)
        if name.endswith("_END") or name.endswith("_START") or name == "ANDROID_SECTION_COUNT":
            continue
        end = names[i + 1].start() if i + 1 < len(names) else len(body)
        ty = None
        for a, b, c in comments:
            if a >= nm.end() and a < end and "|" in c:
                ty = c[2:].split("|")[0].strip()
                break
        if ty is None or ty.rstrip("[]") not in TYPE:
            sys.exit(f"no type for {name}: {ty!r}")
        entries.append((name, ty))
    tags = {}
    def camel(x):
        w = x.lower().split("_")
        return w[0] + "".join(p[:1].upper() + p[1:] for p in w[1:])
    def key_of(section):
        x = section[8:].lower()
        return camel(x[:-5]) + ".info" if x.endswith("_info") and x != "info" else camel(x)
    for name, ty in entries:
        sec = max((s for s in secs if name.startswith("ANDROID_" + s[8:] + "_")), key=len)
        short = camel(name[len("ANDROID_" + sec[8:] + "_"):])
        full = "android." + key_of(sec) + "." + short
        tags.setdefault(sec, []).append((full, ty))
    # Some tags are declared enum[] in the header, but Java's marshalers for their structured
    # values (StreamConfiguration, ReprocessFormatsMap, ...) take them as int32 arrays.
    AS_INT32 = {
        "android.control.availableHighSpeedVideoConfigurations",
        "android.depth.availableDepthStreamConfigurations",
        "android.depth.availableDynamicDepthStreamConfigurations",
        "android.depth.availableRecommendedDepthStreamConfigurations",
        "android.heic.availableHeicStreamConfigurations",
        "android.scaler.availableInputOutputFormatsMap",
        "android.scaler.availableRecommendedInputOutputFormatsMap",
        "android.scaler.availableRecommendedStreamConfigurations",
        "android.scaler.availableStreamConfigurations",
    }
    rows = []
    for si, s in enumerate(secs):
        for ti, (full, ty) in enumerate(tags.get(s, [])):
            rows.append((full, si << 16 | ti, 1 if full in AS_INT32 else TYPE[ty.rstrip("[]")]))
    print("//! Camera metadata tags: name, number and type, from AOSP's camera_metadata_tags.h (Android 11).")
    print("//! Made by tools/camtags.py; do not edit by hand.")
    print()
    print("pub fn by_name(name: &str) -> Option<(i32, i32)> {")
    print("    Some(match name {")
    for full, tag, ty in rows:
        print(f'        "{full}" => ({tag}, {ty}),')
    print("        _ => return None,")
    print("    })")
    print("}")
    print()
    print("pub fn type_of(tag: i32) -> Option<i32> {")
    print("    Some(match tag {")
    # group by type to keep the file smaller
    for ty in range(6):
        ts = [t for _, t, y in rows if y == ty]
        for i in range(0, len(ts), 8):
            print("        " + " | ".join(str(t) for t in ts[i:i + 8]) + f" => {ty}," if len(ts[i:i+8]) > 1 else f"        {ts[i]} => {ty},")
    print("        _ => return None,")
    print("    })")
    print("}")

if __name__ == "__main__":
    main(sys.argv[1])
