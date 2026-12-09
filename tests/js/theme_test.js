// Checks that saved themes fall back safely. Run from the repo root:
//   gjs -m tests/js/theme_test.js

import { readTheme } from "../../crates/app/ui/theme.js";

let failed = 0;

function check(name, got, want) {
  if (got === want) return;
  failed += 1;
  print(`FAIL ${name}: got ${got}, want ${want}`);
}

check("missing theme", readTheme({ getItem: () => null }), "dark");
check("unknown theme", readTheme({ getItem: () => "purple" }), "dark");
check("storage error", readTheme({ getItem: () => { throw new Error("blocked"); } }), "dark");
check("saved Nord theme", readTheme({ getItem: () => "nord" }), "nord");

print(failed === 0 ? "all theme tests pass" : `${failed} failed`);
if (failed > 0) imports.system.exit(1);
