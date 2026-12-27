use super::*;

const MULTILINE_APP: &str = r#"
from fastapi import (
    FastAPI,
    Request as HttpRequest,
)
from collections.abc import Sequence
app = FastAPI()
@app.get("/")
async def index(
    request: HttpRequest,
    items: Sequence[str] | None = None,
) -> dict[str, object]:
    values = [x.strip() for x in items or []]
    return {"values": values, "count": len(values)}
"#;

#[test]
fn actual_tree_recognizes_multiline_decorated_app_and_rejects_fake_shapes() {
    for source in [
        MULTILINE_APP,
        "import os\nclass App:\n    def call(self, **kw):\n        return {'args': kw}\n",
        "from . import helper\ndef fn(value: list[int]):\n    return sum(value) / len(value)\n",
        "from __future__ import annotations\ndef main():\n    return {'a': 1}\n",
        "import os\r\n\r\ndef main():\r\n    pass\r\n",
    ] {
        assert!(
            source_tree_structure(source).is_ok(),
            "known synthetic syntax rejected"
        );
    }
    for source in [
        "import os bogus\ndef f(): not python ???\n",
        "import os\ndef f(!!!): pass\n",
        "import os\ndef f(): not python ???\n",
        "from os import path bogus\ndef f(): pass\n",
        "import os\ndef f(): return hello world\n",
        "# import os\n# def f(): pass\n",
        "\"import os; def f(): pass\"\n",
        "import os\ntext = \"\"\"def fake(): pass\"\"\"\n",
        "import os\ndef missing():\n",
        "import os\ndef f(): pass\nvalue = (\n",
        "import os\nvalue = 3\n",
        "def f(): pass\n",
        "",
        "import os\ndef f(): pass\n\0",
    ] {
        assert!(
            source_tree_structure(source).is_err(),
            "invalid or absent structure"
        );
    }
}

#[test]
fn node_budget_conservatively_rejects_the_whole_syntax_tree() {
    let mut source = String::from("import os\ndef f(): pass\n");
    source.push_str(&"x=0\n".repeat(12_000));
    assert!(source.len() < ENTRY_LIMIT);
    assert_eq!(
        source_tree_structure(&source),
        Err(RejectDetail::ParseBudget)
    );
}
