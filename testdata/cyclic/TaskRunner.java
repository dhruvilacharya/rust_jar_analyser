package cyclic;

public class TaskRunner extends BaseTask implements RunnableTask {
    public void launch() {
        new CycleA().run();
    }

    @Override
    public void execute() {
        new CycleA().run();
    }
}
