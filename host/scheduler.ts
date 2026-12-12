type Task = () => void

// Each call from Ibex owns the encoder until all nested render work settles.
// A commit covers only the mutations which precede it, never a queued tail.
export function createScheduler(batch: { readonly length: number }) {
  const tasks: Task[] = []
  let committed = 0
  return {
    schedule(task: Task) { tasks.push(task) },
    commit() { committed = batch.length },
    begin() { committed = 0 },
    settle() {
      for (let i = 0; i < tasks.length; i++) tasks[i]!()
      tasks.length = 0
      if (committed !== batch.length) throw Error("Uncommitted native operation")
    }
  }
}
