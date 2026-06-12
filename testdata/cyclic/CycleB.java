package cyclic;

public class CycleB {
    public void run() {
        new CycleA().run();
    }
}
