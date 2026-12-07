import { defineConfig } from "vite";
import solid from "@solidjs/vite-plugin";

export default defineConfig({
  plugins: [
    solid({
      solid: {
        staticMarker: "@once",
        builtIns: ["For", "Show", "Switch", "Match"],
      },
    }),
  ],
});
