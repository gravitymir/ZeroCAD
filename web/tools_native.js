// MCP-команды, которые считает сам сервер — без открытой вкладки, ядром на
// Rust (крейт core/, собран в сервер нативно). Работают с файлами сеток на
// диске (STL, 3MF, проект .zcad), модель в редакторе не трогают. Файл — чистые данные, как tools.js:
// сервер вшивает его (src/main.rs) и добавляет эти команды к tools/list,
// `python assets/gen_help.py` вносит их в HELP.md.
const ZC_NATIVE_TOOLS = [
  {
    "name": "mesh_check",
    "description": "Check a mesh file (STL, 3MF or a ZeroCAD .zcad project) without opening the editor (works with no browser tab): triangle count, volume (mm³), bounding box, open edges and edges shared by three or more faces (both 0 = a closed solid a slicer accepts), folded edges. The file is a path or a name in exports/.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "path": {"type": "string", "description": "mesh file (.stl, .3mf, .zcad): absolute path or a name in exports/"}
      },
      "required": ["path"]
    }
  },
  {
    "name": "mesh_repair",
    "description": "Repair a mesh file (STL, 3MF or .zcad) without opening the editor (works with no browser tab): the same repair the editor runs after a boolean — weld split points, close cracks and T-junctions, drop slivers, unfold folded pairs. Writes the result to exports/ (STL, or 3MF with format) and reports the state before and after. The model in the editor is not touched.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "path": {"type": "string", "description": "mesh file (.stl, .3mf, .zcad): absolute path or a name in exports/"},
        "name": {"type": "string", "description": "name of the result in exports/ (default: <file>_repaired)"},
        "format": {"type": "string", "enum": ["stl", "3mf"], "description": "file type of the result (default stl)"}
      },
      "required": ["path"]
    }
  },
  {
    "name": "mesh_boolean",
    "description": "Boolean of two closed solids from files (STL, 3MF or .zcad) without opening the editor (works with no browser tab): union, subtract (a minus b) or intersect, followed by the editor's repair. Writes the result to exports/ (STL, or 3MF with format). The model in the editor is not touched.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "a": {"type": "string", "description": "first solid (.stl, .3mf, .zcad): absolute path or a name in exports/"},
        "b": {"type": "string", "description": "second solid (.stl, .3mf, .zcad): absolute path or a name in exports/"},
        "op": {"type": "string", "enum": ["union", "subtract", "intersect"], "description": "operation; subtract is a minus b"},
        "name": {"type": "string", "description": "name of the result in exports/ (default: <a>_<op>_<b>)"},
        "format": {"type": "string", "enum": ["stl", "3mf"], "description": "file type of the result (default stl)"}
      },
      "required": ["a", "b", "op"]
    }
  }
]
