/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  darkMode: "class",
  theme: {
    extend: {
      colors: {
        ink: {
          950: "#09090b",
          900: "#101014",
          850: "#141419",
          800: "#1b1b22",
          700: "#26262f",
        },
      },
      boxShadow: {
        glow: "0 0 24px rgba(99,102,241,0.35)",
        panel: "0 10px 40px rgba(0,0,0,0.45)",
      },
      fontFamily: {
        ui: ["Inter", "ui-sans-serif", "system-ui", "Segoe UI", "sans-serif"],
      },
    },
  },
  plugins: [],
};
