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
          0: "#131418",
          1: "#1a1b20",
          2: "#22242b",
          3: "#2b2e37",
        },
        accent: {
          DEFAULT: "#7c5cff",
          hover: "#6c4bf0",
          soft: "rgba(124, 92, 255, 0.14)",
        },
      },
    },
  },
  plugins: [],
};
