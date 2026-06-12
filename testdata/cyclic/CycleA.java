package cyclic;

public class CycleA {
    public void run() {
        new CycleB().run();
    }
}
