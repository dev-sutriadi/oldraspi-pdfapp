// Run by `mutool run serve.js`. Keeps one document open and answers requests, one JSON
// object per line, so that a page does not cost a new process and a new look at the file.
// Standard output is buffered and cannot be flushed from here: every answer is followed by
// enough blanks to push it out. The program ends when its input is closed.
var blanks = new Array(8193).join(" ");
var doc = null, count = 0;
// What the last page was read into, for its other parts and for other resolutions.
var none = { page: -1, list: null, ops: 0, strips: null, form: "" };
var kept = none;
// With more drawing steps than this, a page is drawn strip by strip.
var HEAVY = 4000;

var COPIED = ["clipPath", "clipStrokePath", "fillText", "clipText", "strokeText", "clipStrokeText", "ignoreText",
    "fillShade", "fillImage", "fillImageMask", "clipImageMask", "popClip", "beginMask", "endMask", "beginGroup",
    "endGroup", "beginTile", "endTile", "beginLayer", "endLayer", "setDefaultColorSpaces"];

function read(number, page) {
    if (kept.page === number) return;
    kept = { page: number, list: page.toDisplayList(true), ops: 0, strips: null, form: "" };
    var counter = {};
    counter.fillPath = counter.strokePath = function () { kept.ops++; };
    kept.list.run(counter, Matrix.identity);
}

// MuPDF looks at every line of a drawing for every part of a page. Sorting the lines by strip
// once makes a strip cost only what is in it.
function split(r, m) {
    var form = [r.scale, r.rotate, r.parts].join(" ");
    if (kept.form === form) return;
    kept.strips = null;
    gc();
    var n = r.parts, strips = [], devices = [], sorter = {};
    for (var i = 0; i < n; ++i) {
        strips.push(new DisplayList([0, 0, r.w, r.h]));
        devices.push(new DisplayListDevice(strips[i]));
    }
    COPIED.forEach(function (name) {
        sorter[name] = function () {
            for (var i = 0; i < n; ++i) devices[i][name].apply(devices[i], arguments);
        };
    });
    function put(name, box, args) {
        var first = Math.max(0, Math.floor((box[1] - 2) / r.step)), last = Math.min(n - 1, Math.floor((box[3] + 2) / r.step));
        // The last strip also has what is left over below it.
        if (first >= n) first = n - 1;
        for (var i = first; i <= last; ++i) devices[i][name].apply(devices[i], args);
    }
    sorter.fillPath = function (path, rule, matrix) { put("fillPath", path.getBounds(null, matrix), arguments); };
    sorter.strokePath = function (path, stroke, matrix) { put("strokePath", path.getBounds(stroke, matrix), arguments); };
    kept.list.run(sorter, m);
    devices.forEach(function (d) { d.close(); });
    kept.strips = strips;
    kept.form = form;
}

function size(number) {
    var page = doc.findPage(number);
    function box(name) {
        var v = page.getInheritable(name);
        if (!v || !v.isArray() || v.length < 4) return "- - - -";
        return [0, 1, 2, 3].map(function (i) { return Number(v.get(i).asNumber()) || 0; }).join(" ");
    }
    var rotate = page.getInheritable("Rotate"), unit = page.get("UserUnit");
    return box("MediaBox") + " " + box("CropBox") + " " +
        (rotate && rotate.isNumber() ? rotate.asNumber() : 0) + " " +
        (unit && unit.isNumber() ? unit.asNumber() : 1);
}

function open(path, password) {
    doc = null;
    kept = none;
    gc();
    doc = Document.openDocument(path);
    if (doc.needsPassword() && !doc.authenticatePassword(password)) {
        doc = null;
        throw new Error("cannot authenticate password");
    }
    count = doc.countPages();
    var out = ["sizes " + count];
    for (var i = 0; i < count; ++i) {
        var line = "- - - - - - - - 0 1";
        try { line = size(i); } catch (e) { }
        out.push(line);
    }
    print(out.join("\n"));
}

// Draws the rows y0 to y1 of a page that is w by h pixels at this scale.
function render(r) {
    if (r.trim && r.page !== kept.page) {
        kept = none;
        gc();
        emptyStore();
    }
    var page = doc.loadPage(r.page), b = page.getBounds(), s = r.scale;
    var m = { 0: [s, 0, 0, s, -b[0] * s, -b[1] * s], 90: [0, s, -s, 0, b[3] * s, -b[0] * s],
              180: [-s, 0, 0, -s, b[2] * s, b[3] * s], 270: [0, -s, s, 0, -b[1] * s, b[2] * s] }[r.rotate];
    read(r.page, page);
    if (kept.ops > HEAVY && !r.step) {
        // The window asks again for strips.
        print("heavy");
        return;
    }
    var pixels = new Pixmap(ColorSpace.DeviceRGB, [0, r.y0, r.w, r.y1], false);
    pixels.clear(255);
    var device = new DrawDevice(Matrix.identity, pixels);
    if (r.step) {
        split(r, m);
        kept.strips[r.part].run(device, Matrix.identity);
    } else {
        kept.list.run(device, m);
    }
    device.close();
    print("image");
    pixels.saveAsPNM("/dev/stdout");
    page = device = pixels = null;
    gc();
}

for (;;) {
    var line;
    try { line = readline(); } catch (e) { break; }
    if (!line) break;
    try {
        var request = JSON.parse(line);
        if (request.open) open(request.open, request.password);
        else render(request);
    } catch (e) {
        print("error " + String(e.message || e).replace(/\s+/g, " "));
    }
    print(blanks);
}
