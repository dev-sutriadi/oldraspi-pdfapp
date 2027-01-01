// Run by `mutool run edit.js job.json`. Changes a PDF and writes the result to another file.
// Everything, passwords included, comes from the job file so that nothing shows in `ps`.
var job = JSON.parse(read(scriptArgs[0]));

function open(path, password) {
    var doc = Document.openDocument(path);
    if (doc.needsPassword() && !doc.authenticatePassword(password || ""))
        throw new Error(password ? "cannot authenticate password" : "needs-password");
    if (!doc.asPDF())
        throw new Error("not-a-pdf");
    return doc;
}

var doc = open(job.input, job.password);
var count = doc.countPages();

function all() {
    var list = [];
    for (var i = 0; i < count; ++i) list.push(i);
    return list;
}

// The picture is fitted into the rectangle dragged; a mere click gives it a usual size.
// Its appearance is turned against the page's rotation so that it stands upright.
function stamp(number, page, note, a) {
    var image = new Image(a.path);
    var iw = image.getWidth(), ih = image.getHeight();
    var x = a.rect[0], y = a.rect[1], w = a.rect[2] - x, h = a.rect[3] - y;
    if (w < 8 || h < 8) {
        var bounds = page.getBounds();
        w = Math.min(iw * 0.75, 200, (bounds[2] - bounds[0]) / 2);
        h = w * ih / iw;
    }
    var scale = Math.min(w / iw, h / ih);
    w = iw * scale;
    h = ih * scale;
    note.setRect([x, y, x + w, y + h]);
    var rotate = rotation(number);
    var matrix = { 0: [1, 0, 0, 1, 0, 0], 90: [0, 1, -1, 0, 0, 0], 180: [-1, 0, 0, -1, 0, 0],
                   270: [0, -1, 1, 0, 0, 0] }[rotate];
    var bw = rotate % 180 ? h : w, bh = rotate % 180 ? w : h;
    var resources = doc.addObject({ XObject: { I: doc.addImage(image) } });
    note.setAppearance(null, null, matrix, [0, 0, bw, bh], resources,
                       "q " + bw + " 0 0 " + bh + " 0 0 cm /I Do Q");
}

function annotate(number, a) {
    var page = doc.loadPage(number);
    var r = a.rect;
    var kinds = { text: "FreeText", note: "Text", highlight: "Highlight", underline: "Underline",
                  strikeout: "StrikeOut", box: "Square", ellipse: "Circle", cover: "Square",
                  line: "Line", arrow: "Line", ink: "Ink", image: "Stamp" };
    var note = page.createAnnotation(kinds[a.kind]);
    if (a.kind === "text") {
        note.setRect(r);
        note.setContents(a.text);
        note.setDefaultAppearance("Helv", a.size, a.color);
        note.setBorderWidth(0);
    } else if (a.kind === "note") {
        note.setRect(r);
        note.setContents(a.text);
    } else if (a.kind === "highlight" || a.kind === "underline" || a.kind === "strikeout") {
        note.setQuadPoints([[r[0], r[1], r[2], r[1], r[0], r[3], r[2], r[3]]]);
        note.setColor(a.kind === "highlight" ? [1, 0.88, 0.25] : a.color);
    } else if (a.kind === "box" || a.kind === "ellipse") {
        note.setRect(r);
        note.setColor(a.color);
        note.setBorderWidth(2);
    } else if (a.kind === "cover") {
        note.setRect(r);
        note.setColor([]);
        note.setInteriorColor([1, 1, 1]);
        note.setBorderWidth(0);
    } else if (a.kind === "line" || a.kind === "arrow") {
        note.setLine(a.points[0], a.points[1]);
        note.setColor(a.color);
        note.setInteriorColor(a.color);
        note.setBorderWidth(2);
        if (a.kind === "arrow") note.setLineEndingStyles("None", "ClosedArrow");
    } else if (a.kind === "ink") {
        note.setInkList([a.points]);
        note.setColor(a.color);
        note.setBorderWidth(2);
    } else {
        stamp(number, page, note, a);
    }
    note.update();
    if (a.kind === "text" && a.art) draw(number, note, a);
}

// Puts a ready drawing over the box, upright on a turned page. It must come after update(),
// which would otherwise replace it.
function draw(number, note, a) {
    var w = a.rect[2] - a.rect[0], h = a.rect[3] - a.rect[1];
    var matrix = { 0: [1, 0, 0, 1, 0, 0], 90: [0, 1, -1, 0, 0, 0], 180: [-1, 0, 0, -1, 0, 0],
                   270: [0, -1, 1, 0, 0, 0] }[rotation(number)];
    note.setAppearance(null, null, matrix, [0, 0, w, h], doc.addObject({}), a.art);
}

function rotation(number) {
    var value = doc.findPage(number).getInheritable("Rotate");
    var degrees = value && value.isNumber() ? value.asNumber() : 0;
    return ((degrees % 360) + 360) % 360;
}

// graftPage leaves the annotations behind, so they are copied one by one. Links and form
// fields point elsewhere in their document and are left out.
function copyAnnotations(to, other, from) {
    var source = other.findPage(from).get("Annots");
    if (!source || !source.isArray()) return;
    var page = doc.findPage(to);
    var list = page.get("Annots");
    if (!list || !list.isArray()) {
        list = doc.newArray();
        page.put("Annots", list);
    }
    var map = doc.newGraftMap();
    for (var i = 0; i < source.length; ++i) {
        var a = source.get(i);
        var type = a.get("Subtype");
        type = type && type.isName() ? type.asName() : "";
        if (type === "" || type === "Link" || type === "Widget" || type === "Popup") continue;
        a.delete("P");
        a.delete("Popup");
        a.delete("IRT");
        var copy = map.graftObject(a);
        copy.put("P", page);
        list.push(copy);
    }
}

if (job.op === "rotate") {
    job.pages.forEach(function (i) {
        doc.findPage(i).put("Rotate", (rotation(i) + job.degrees) % 360);
    });
} else if (job.op === "arrange") {
    // Keeps the pages listed, in that order: deleting, moving and taking pages out.
    doc.rearrangePages(job.pages);
} else if (job.op === "blank") {
    var bounds = doc.loadPage(Math.min(job.at, count - 1)).getBounds();
    var box = [0, 0, bounds[2] - bounds[0], bounds[3] - bounds[1]];
    doc.insertPage(job.at, doc.addPage(box, 0, {}, ""));
} else if (job.op === "insert") {
    var at = job.at;
    job.files.forEach(function (path) {
        var other = open(path, "");
        var pages = other.countPages();
        for (var i = 0; i < pages; ++i, ++at) {
            doc.graftPage(at, other, i);
            copyAnnotations(at, other, i);
        }
    });
} else if (job.op === "annotate") {
    job.items.forEach(function (a) { annotate(a.page, a); });
} else if (job.op === "clear") {
    var page = doc.loadPage(job.page);
    page.getAnnotations().forEach(function (a) { page.deleteAnnotation(a); });
} else if (job.op === "notes") {
    doc.loadPage(job.page).getAnnotations().forEach(function (a) {
        var type = a.getType();
        if (type === "FreeText" || type === "Popup") return;
        var text = a.getContents();
        if (text) print(text);
    });
}

if (job.op === "annotate") {
    // The input is the output here, a copy of the document.
    if (doc.canBeSavedIncrementally()) doc.save(job.output, "incremental");
    else doc.save(job.output + ".new", job.save);
} else if (job.op !== "notes") {
    doc.save(job.output, job.save);
}
