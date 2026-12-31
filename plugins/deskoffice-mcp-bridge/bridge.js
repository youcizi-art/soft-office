(function (window) {
  "use strict";

  var MCP_BASE = "http://127.0.0.1:17890";
  var pluginId =
    "oo-native-" +
    Date.now().toString(36) +
    "-" +
    Math.random().toString(36).slice(2, 10);
  var pollingActive = false;

  function getEditorMeta() {
    var info = (window.Asc && window.Asc.plugin && window.Asc.plugin.info) || {};
    return {
      pluginId: pluginId,
      editorType: info.editorType || "word",
      documentTitle: info.documentTitle || "",
      guid: info.guid || "",
    };
  }

  function postJson(path, payload) {
    return fetch(MCP_BASE + path, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }).catch(function () {
      return null;
    });
  }

  function replyToServer(requestId, ok, data, error) {
    return postJson("/internal/plugin/result", {
      pluginId: pluginId,
      requestId: requestId,
      ok: ok,
      data: data,
      error: error,
    });
  }

  function runInEditor(scriptBody, scopeParams, requestId) {
    try {
      window.Asc.scope = scopeParams || {};
      var fn = new Function(scriptBody);
      window.Asc.plugin.callCommand(fn, false, true, function (returnValue) {
        if (returnValue && returnValue.__mcpError) {
          replyToServer(requestId, false, null, String(returnValue.__mcpError));
        } else {
          replyToServer(
            requestId,
            true,
            returnValue === undefined ? { ok: true } : returnValue,
            null
          );
        }
      });
    } catch (err) {
      replyToServer(requestId, false, null, String(err));
    }
  }

  function buildToolScript(toolName) {
    switch (toolName) {
      case "sheet_get_overview":
        return `
          try {
            var sheets = Api.GetSheets();
            var active = Api.GetActiveSheet();
            var sel = active ? active.GetSelection() : null;
            return {
              activeSheet: active ? active.GetName() : "",
              selection: sel ? sel.GetAddress(false, false, "xlA1", false) : "A1",
              sheets: sheets.map(function (s, idx) { return { index: idx, name: s.GetName() }; })
            };
          } catch (e) { return { __mcpError: String(e) }; }
        `;
      case "sheet_read_range":
        return `
          try {
            var sheet = Asc.scope.sheetName ? Api.GetSheet(Asc.scope.sheetName) : Api.GetActiveSheet();
            if (!sheet) return { __mcpError: "Sheet not found" };
            var r = sheet.GetRange(Asc.scope.range || "A1:E10");
            return {
              sheetName: sheet.GetName(),
              range: r.GetAddress(false, false, "xlA1", false),
              values: r.GetValue()
            };
          } catch (e) { return { __mcpError: String(e) }; }
        `;
      case "sheet_write_values":
        return `
          try {
            var sheet = Asc.scope.sheetName ? Api.GetSheet(Asc.scope.sheetName) : Api.GetActiveSheet();
            if (!sheet) return { __mcpError: "Sheet not found" };
            var vals = Asc.scope.values || [];
            var start = sheet.GetRange(Asc.scope.startCell || "A1");
            var r0 = start.GetRow();
            var c0 = start.GetCol();
            for (var i = 0; i < vals.length; i++) {
              var row = vals[i] || [];
              for (var j = 0; j < row.length; j++) {
                sheet.GetRangeByNumber(r0 + i, c0 + j).SetValue(row[j]);
              }
            }
            return { sheetName: sheet.GetName(), rows: vals.length };
          } catch (e) { return { __mcpError: String(e) }; }
        `;
      case "sheet_set_formulas":
        return `
          try {
            var sheet = Asc.scope.sheetName ? Api.GetSheet(Asc.scope.sheetName) : Api.GetActiveSheet();
            if (!sheet) return { __mcpError: "Sheet not found" };
            var entries = Asc.scope.entries || [];
            var out = [];
            for (var i = 0; i < entries.length; i++) {
              var item = entries[i];
              var f = String(item.formula || "");
              if (f && f.charAt(0) !== "=") f = "=" + f;
              var cell = sheet.GetRange(item.cell);
              cell.SetValue(f);
              out.push({ cell: item.cell, formula: f, value: cell.GetValue() });
            }
            return { sheetName: sheet.GetName(), applied: out };
          } catch (e) { return { __mcpError: String(e) }; }
        `;
      case "sheet_format_range":
        return `
          try {
            var sheet = Asc.scope.sheetName ? Api.GetSheet(Asc.scope.sheetName) : Api.GetActiveSheet();
            if (!sheet) return { __mcpError: "Sheet not found" };
            var r = sheet.GetRange(Asc.scope.range || "A1");
            if (typeof Asc.scope.bold === "boolean") r.SetBold(Asc.scope.bold);
            if (typeof Asc.scope.fontSize === "number") r.SetFontSize(Asc.scope.fontSize);
            if (Asc.scope.fontColor) {
              var fc = Asc.scope.fontColor.replace("#", "");
              r.SetFontColor(Api.CreateColorFromRGB(parseInt(fc.slice(0,2),16), parseInt(fc.slice(2,4),16), parseInt(fc.slice(4,6),16)));
            }
            if (Asc.scope.backgroundColor) {
              var bc = Asc.scope.backgroundColor.replace("#", "");
              r.SetFillColor(Api.CreateColorFromRGB(parseInt(bc.slice(0,2),16), parseInt(bc.slice(2,4),16), parseInt(bc.slice(4,6),16)));
            }
            return { sheetName: sheet.GetName(), styled: true };
          } catch (e) { return { __mcpError: String(e) }; }
        `;
      case "doc_read_content":
        return `
          try {
            var doc = Api.GetDocument();
            var count = doc.GetElementsCount();
            var lines = [];
            for (var i = 0; i < count; i++) {
              var el = doc.GetElement(i);
              if (el && el.GetText) lines.push(el.GetText());
            }
            return { content: lines.join("\\n"), paragraphsCount: count };
          } catch (e) { return { __mcpError: String(e) }; }
        `;
      case "doc_insert_or_replace":
        return `
          try {
            var doc = Api.GetDocument();
            var mode = Asc.scope.mode || "append";
            var text = String(Asc.scope.text || "");
            if (mode === "replace_match" && Asc.scope.find) {
              doc.SearchAndReplace({ searchString: String(Asc.scope.find), replaceString: text, matchCase: false });
              return { mode: mode, replaced: true };
            }
            if (mode === "replace_all") {
              doc.RemoveAllElements();
            }
            var lines = text.split(/\\r?\\n/);
            for (var i = 0; i < lines.length; i++) {
              var p = Api.CreateParagraph();
              p.AddText(lines[i]);
              doc.Push(p);
            }
            return { mode: mode, insertedLines: lines.length };
          } catch (e) { return { __mcpError: String(e) }; }
        `;
      case "slide_add_page":
        return `
          try {
            var pres = Api.GetPresentation();
            var slide = Api.CreateSlide();
            pres.AddSlide(slide);
            var titleShape = Api.CreateShape("rect", 260 * 36000, 35 * 36000, Api.CreateNoFill(), Api.CreateStroke(0, Api.CreateNoFill()));
            titleShape.SetPosition(25 * 36000, 18 * 36000);
            var tp = titleShape.GetDocContent().GetElement(0);
            tp.AddText(String(Asc.scope.title || "Untitled Slide"));
            tp.SetFontSize(48);
            tp.SetBold(true);
            slide.AddObject(titleShape);
            var bullets = Asc.scope.bullets || [];
            if (bullets.length > 0) {
              var bodyShape = Api.CreateShape("rect", 260 * 36000, 110 * 36000, Api.CreateNoFill(), Api.CreateStroke(0, Api.CreateNoFill()));
              bodyShape.SetPosition(25 * 36000, 60 * 36000);
              var content = bodyShape.GetDocContent();
              for (var i = 0; i < bullets.length; i++) {
                var bp = i === 0 ? content.GetElement(0) : Api.CreateParagraph();
                bp.AddText("• " + String(bullets[i]));
                bp.SetFontSize(28);
                if (i > 0) content.Push(bp);
              }
              slide.AddObject(bodyShape);
            }
            return { slidesCount: pres.GetSlidesCount(), addedTitle: Asc.scope.title };
          } catch (e) { return { __mcpError: String(e) }; }
        `;
      case "pdf_extract_text":
        return `
          try {
            var doc = Api.GetDocument();
            var count = doc.GetElementsCount();
            var lines = [];
            for (var i = 0; i < count; i++) {
              var el = doc.GetElement(i);
              if (el && el.GetText) lines.push(el.GetText());
            }
            return { content: lines.join("\\n"), elementsCount: count };
          } catch (e) { return { __mcpError: String(e) }; }
        `;
      case "save_document":
        return `
          try {
            Api.Save();
            return { saved: true };
          } catch (e) { return { __mcpError: String(e) }; }
        `;
      default:
        return null;
    }
  }

  function handleCommand(cmd) {
    if (!cmd || !cmd.requestId) return;
    var toolName = cmd.toolName;
    var args = cmd.arguments || {};

    if (toolName === "execute_office_script") {
      runInEditor(String(args.script || ""), args.scope || {}, cmd.requestId);
      return;
    }

    var script = buildToolScript(toolName);
    if (!script) {
      replyToServer(
        cmd.requestId,
        false,
        null,
        "Unsupported native ONLYOFFICE MCP tool: " + toolName
      );
      return;
    }
    runInEditor(script, args, cmd.requestId);
  }

  function pollLoop() {
    if (!pollingActive) return;
    fetch(
      MCP_BASE +
        "/internal/plugin/poll?pluginId=" +
        encodeURIComponent(pluginId)
    )
      .then(function (res) {
        if (!res.ok) throw new Error("HTTP " + res.status);
        return res.json();
      })
      .then(function (payload) {
        if (payload && payload.command) {
          handleCommand(payload.command);
        }
        window.setTimeout(pollLoop, 150);
      })
      .catch(function () {
        // DeskOffice 未运行或网络短暂抖动时，2 秒后自动重连
        window.setTimeout(function () {
          postJson("/internal/plugin/register", getEditorMeta()).then(pollLoop);
        }, 2000);
      });
  }

  function startBridge() {
    if (pollingActive) return;
    pollingActive = true;
    postJson("/internal/plugin/register", getEditorMeta()).then(pollLoop);
  }

  if (window.Asc && window.Asc.plugin) {
    window.Asc.plugin.init = function () {
      startBridge();
    };
    window.Asc.plugin.button = function () {};
  } else {
    window.addEventListener("load", startBridge);
  }
})(window);
