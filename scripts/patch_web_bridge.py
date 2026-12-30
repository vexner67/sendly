from pathlib import Path
import sys

def patch_bridge(path):
    source = path.read_text()
    caret = "for (const field of [h.textarea, h.input, h.password]) placeField(field, rect);"
    anchored = """for (const field of [h.textarea, h.input, h.password]) {
        const anchor = field === h.password && h.passwordAnchorRect;
        const bounds = anchor ? [anchor[0] + ox, anchor[1] + oy, anchor[2], anchor[3]] : rect;
        placeField(field, bounds);
    }"""
    label = "    field._a11yOwnerKey = f ? (h.key || '') : '';"
    geometry = """    if (field === h.password) {
        h.passwordAnchorRect = f?.sec && Array.isArray(f.r) ? f.r : null;
        if (h.passwordAnchorRect) {
            const [ox, oy] = caretOrigin(h);
            const [x, y, w, height] = h.passwordAnchorRect;
            placeField(field, [x + ox, y + oy, w, height]);
        }
    }
"""
    if source.count(caret) != 1 or source.count(label) != 1:
        raise RuntimeError("Pinned Rune input bridge changed; review password geometry patch")
    path.write_text(source.replace(caret, anchored).replace(label, geometry + label))

paths = list(Path(sys.argv[1]).glob("snippets/**/bridge.js"))
if len(paths) != 1:
    raise RuntimeError("Expected one Rune browser bridge")
patch_bridge(paths[0])
