// A slow rule: answering takes a third of a second. The host answers calls
// at once on several realms, so four calls take about as long as one.
import { context, defineConfig } from "akhook"

export default defineConfig([
  {
    id: "slow",
    on: "turn.before",
    then: async (event, matches, { exec }) => {
      await exec("sleep", ["0.3"])
      return context("checked")
    },
  },
])
