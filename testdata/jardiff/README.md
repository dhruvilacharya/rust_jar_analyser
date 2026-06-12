# JAR diff test fixtures

Rebuild the fixture JARs with:

```bash
cd testdata/jardiff
javac -d v1/out v1/*.java && jar cf jardiff-v1.jar -C v1/out .
javac -d v2/out v2/*.java && jar cf jardiff-v2.jar -C v2/out .
```
