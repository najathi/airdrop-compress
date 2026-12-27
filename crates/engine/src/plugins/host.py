"""Runs one plugin call in its sandboxed process: one JSON request in, one marked JSON line out."""

import importlib.util
import json
import sys
import traceback
from pathlib import Path

from airdrop_compress.plugins.api import PluginContext, PluginSkip


def run(request):
    folder = Path(request["plugin_dir"])
    ctx = PluginContext(Path(request["input"]), Path(request["output_dir"]), request["settings"], request["id"])
    sys.path.insert(0, str(folder))  # lets the plugin import its own modules
    try:
        spec = importlib.util.spec_from_file_location("dropfold_plugin", folder / request["entry"])
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        if not callable(getattr(module, "process", None)):
            return {"error": "the plugin has no process(ctx) function"}
        module.process(ctx)
    except PluginSkip as e:
        return {"skip": str(e) or "skipped by plugin"}
    except Exception as e:
        return {"error": f"{type(e).__name__}: {e}", "trace": traceback.format_exc(limit=8)}
    return {"outputs": ctx.outputs}


request = json.loads(sys.stdin.read())
results, sys.stdout = sys.stdout, sys.stderr  # what the plugin prints goes to the log
print(request["mark"] + json.dumps(run(request)), file=results, flush=True)
