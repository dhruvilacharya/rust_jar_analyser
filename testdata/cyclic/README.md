# Cyclic dependency test fixture

Build the JAR (requires JDK):

```bash
cd testdata/cyclic
javac *.java
jar cf ../cyclic-test.jar cyclic/*.class
```

Classes:

- `CycleA` / `CycleB` — mutual invoke dependency (2-node cycle)
- `AcyclicRoot` — depends on `CycleA` only
- `TaskRunner` extends `BaseTask`, implements `RunnableTask` — structural edges for tests
