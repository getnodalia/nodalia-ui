# nodalia-ui-egui

Shows an interface made with `nodalia-ui-core` inside an egui app, so that an app can move one panel at a
time.

```bash
cargo run -p nodalia-ui-egui --example catalogue               # in a window
cargo run -p nodalia-ui-egui --example catalogue -- shot.png   # as a picture
cargo bench -p nodalia-ui-egui --bench compare                 # the same content in egui and in the core
```

Results and how to read them: `docs/framework/benchmarks.md`.
