/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{js,ts,jsx,tsx}"],
  theme: {
    extend: {
      fontFamily: {
        brand: ['"Satoshi"', "Inter", '"Segoe UI"', "system-ui", "sans-serif"],
        sans: ['"Inter"', '"Segoe UI Variable Text"', '"Segoe UI"', "system-ui", "sans-serif"],
      },
      colors: {
        surface: {
          0: "#09090b",
          1: "#111114",
          2: "#18181c",
          3: "#222228",
        },
        accent: {
          DEFAULT: "#7c5cff",
          hover: "#6b47ff",
          soft: "rgba(124, 92, 255, 0.14)",
        },
      },
    },
  },
  plugins: [],
};
