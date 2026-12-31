use serde_json::{json, Value};

/// 返回暴露给外部 Agent 的全部 MCP Tools 元数据定义
pub fn get_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "cloud_list_documents",
            "description": "List documents and categories from the connected office-website cloud library.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "search": { "type": "string", "description": "Optional filename keyword filter" },
                    "type": { "type": "string", "description": "Filter by type: All, Excel, Word, PowerPoint, PDF, Markdown" },
                    "categoryId": { "type": "string", "description": "Optional category ID" },
                    "page": { "type": "integer", "default": 1 },
                    "pageSize": { "type": "integer", "default": 30 }
                }
            }
        }),
        json!({
            "name": "get_workspace_tabs",
            "description": "List all currently open document tabs in DeskOffice, including active tab ID, type, dirty status, and cloudDocId.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "open_document",
            "description": "Open a cloud document by cloudDocId or a local Windows file by filePath inside DeskOffice.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cloudDocId": { "type": "string", "description": "Document ID from office-website cloud" },
                    "filePath": { "type": "string", "description": "Absolute local file path on Windows" }
                }
            }
        }),
        json!({
            "name": "create_document",
            "description": "Create and activate a new blank document tab in DeskOffice.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "docType": { "type": "string", "enum": ["xlsx", "docx", "pptx", "pdf", "md", "note", "table"] },
                    "title": { "type": "string", "description": "Optional document title" }
                },
                "required": ["docType"]
            }
        }),
        json!({
            "name": "save_document",
            "description": "Save the active (or specified) document tab back to its local path or office-website cloud storage.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string", "description": "Optional tab ID; defaults to active tab" },
                    "target": { "type": "string", "enum": ["auto", "cloud", "local"], "default": "auto" },
                    "filePath": { "type": "string", "description": "Optional destination path when saving locally" },
                    "cloudName": { "type": "string", "description": "Filename when uploading a brand-new file to cloud" },
                    "categoryId": { "type": "string", "description": "Optional target category ID for cloud upload" }
                }
            }
        }),
        json!({
            "name": "sheet_get_overview",
            "description": "Get active Univer spreadsheet sheet names, dimensions, and current selection range.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "sheet_read_range",
            "description": "Read cell values and formulas from a spreadsheet A1 range (e.g. 'A1:F20').",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "range": { "type": "string", "description": "A1 notation range, e.g. A1:D10" },
                    "sheetName": { "type": "string", "description": "Optional sheet name; defaults to active sheet" }
                },
                "required": ["range"]
            }
        }),
        json!({
            "name": "sheet_write_values",
            "description": "Write a 2D array of values into the active Univer spreadsheet starting at startCell.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "startCell": { "type": "string", "description": "Top-left A1 cell, e.g. A1" },
                    "values": {
                        "type": "array",
                        "items": { "type": "array" },
                        "description": "2D array of strings, numbers, or booleans"
                    },
                    "sheetName": { "type": "string", "description": "Optional target sheet name" }
                },
                "required": ["startCell", "values"]
            }
        }),
        json!({
            "name": "sheet_set_formulas",
            "description": "Set Excel formulas in specified cells and return recalculated values from Univer formula engine.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "entries": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "cell": { "type": "string" },
                                "formula": { "type": "string" }
                            },
                            "required": ["cell", "formula"]
                        }
                    },
                    "sheetName": { "type": "string" }
                },
                "required": ["entries"]
            }
        }),
        json!({
            "name": "sheet_format_range",
            "description": "Apply visual styling (bold, fontColor, backgroundColor, fontSize) to a range.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "range": { "type": "string" },
                    "bold": { "type": "boolean" },
                    "fontColor": { "type": "string", "description": "Hex color e.g. #FFFFFF" },
                    "backgroundColor": { "type": "string", "description": "Hex color e.g. #4F46E5" },
                    "fontSize": { "type": "number" },
                    "sheetName": { "type": "string" }
                },
                "required": ["range"]
            }
        }),
        json!({
            "name": "doc_read_content",
            "description": "Read full plain text content of the active Word (.docx) or Markdown (.md) document.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "doc_insert_or_replace",
            "description": "Insert, append, or replace text in the active Word (.docx) or Markdown (.md) document.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["append", "replace_all", "replace_match"], "default": "append" },
                    "text": { "type": "string", "description": "Content to insert or replace with" },
                    "find": { "type": "string", "description": "Target substring when mode is replace_match" }
                },
                "required": ["text"]
            }
        }),
        json!({
            "name": "pdf_extract_text",
            "description": "Extract text from pages of the active PDF tab.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "startPage": { "type": "integer", "default": 1 },
                    "endPage": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "slide_add_page",
            "description": "Append a new slide with title and bullet points to the active Presentation (.pptx) tab.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "bullets": {
                        "type": "array",
                        "items": { "type": "string" }
                    }
                },
                "required": ["title"]
            }
        }),
        json!({
            "name": "execute_office_script",
            "description": "Execute raw OnlyOffice Document Builder JavaScript (using global `Api` and `Asc.scope`) directly inside the active Word, Excel, PowerPoint, or PDF editor with full native Undo support.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "script": { "type": "string", "description": "JavaScript body using OnlyOffice Api (e.g. 'var doc = Api.GetDocument(); ... return result;')" },
                    "scope": { "type": "object", "description": "Optional JSON object injected into Asc.scope" }
                },
                "required": ["script"]
            }
        }),
    ]
}
