// background: a slow check runs after a command without holding the agent
// up; what it finds reaches the model with the session's next event.
import { defineConfig } from "akhook"
import { context } from "akhook/then"
import { argv } from "akhook/when"

export default defineConfig([
  {
    id: "audit-after-install",
    on: "tool.after",
    when: ({ command }) => argv(command, ["npm", "install"]),
    background: true,
    then: async () => {
      await new Promise((done) => setTimeout(done, 200)) // stands in for `npm audit`
      return context("npm audit: 2 moderate vulnerabilities in the packages just installed")
    },
  },
])
