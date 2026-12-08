mod common;

use common::{files, spawn};
use liquid_app_runtime::NoHost;
use std::collections::BTreeMap;

const APP: &str = "import { app } from \"liquid:app\";\n\nexport default app({ tables: {}, queries: {}, actions: {} });\n";

const COUNTER: &str = "import { Stack, Text, Button, useState } from \"liquid:app\";\n\nexport default function Counter() {\n  const [count, setCount] = useState(0);\n  return (\n    <Stack>\n      <Text>{`Count ${count}`}</Text>\n      <Button onPress={() => setCount(count + 1)}>Add</Button>\n    </Stack>\n  );\n}\n";

fn app_with(ui: &str) -> BTreeMap<String, String> {
    files(&[("app.ts", APP), ("ui.tsx", ui)])
}

#[test]
fn closing_the_last_view_stops_the_worker_process() {
    let mut worker = spawn();
    worker
        .load("app.ts", app_with(COUNTER))
        .expect("the App loads");
    worker.open_view(1, &mut NoHost).expect("the view opens");
    worker
        .open_view(2, &mut NoHost)
        .expect("a second view opens");
    worker.close_view(1);
    assert!(worker.pid().is_some(), "a view is still open");
    worker.close_view(2);
    assert_eq!(worker.pid(), None, "no view keeps the worker running");
}
