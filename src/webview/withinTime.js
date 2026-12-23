// How long a read from the server may take before the view treats it as failed.
export const READ_TIMEOUT_MS = 20_000

// `promise`, or a rejection once `ms` pass with no answer.
export function withinTime(promise, ms = READ_TIMEOUT_MS) {
  let timer
  const late = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error('The server took too long to answer.')), ms)
  })
  return Promise.race([promise, late]).finally(() => clearTimeout(timer))
}
