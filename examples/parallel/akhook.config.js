// A slow rule: answering takes a third of a second. The host answers calls
// at once on several realms, so four calls take about as long as one.
import { defineConfig } from "akhook"
import { context } from "akhook/then"

export default defineConfig([
  {
    id: "slow",
    on: "turn.before",
    then: async () => {
      await new Promise((done) => setTimeout(done, 300))
      return context("checked")
    },
  },
])
