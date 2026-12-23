// Workspace symbols follow the previous editor's 24 px icon grid.
const paths = {
  world: "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12M2 12H22M12 2C5 9 5 15 12 22C19 15 19 9 12 2Z",
  model: "M12 2L22 7V17L12 22L2 17V7ZM2 7L12 12L22 7M12 12V22",
  material: "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12M3 16C11 17 18 11 17 4M7 20Q17 18 21 9",
  animation: "M12 3L21 12L12 21L3 12ZM10 9L15 12L10 15Z",
  sound: "M2 10V14M6 6V18M10 2V22M14 8V16M18 5V19M22 10V14",
  light: "M17 12A5 5 0 1 1 7 12A5 5 0 1 1 17 12M12 1V4M12 20V23M1 12H4M20 12H23M4 4L6 6M18 18L20 20M4 20L6 18M18 6L20 4",
  camera: "M2 6H15V18H2ZM15 10L22 6V18L15 14",
  assets: "M2 5H10L12 8H22V20H2ZM2 10H22",
  import: "M12 2V15M6 9L12 15L18 9M3 15V21H21V15",
  console: "M3 4H21V20H3ZM7 9L10 12L7 15M13 15H17",
  performance: "M2 13H7L10 5L14 19L17 11H22",
  startup: "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12M12 6V12L16 14",
  reset: "M4 12A8 8 0 1 1 6 18M4 5V12H11",
  rotate: "M21 12A9 9 0 1 1 17 5M21 3V10H14M12 10V14M10 12H14",
  settings: "M3 6H8M12 6H21M3 12H14M18 12H21M3 18H6M10 18H21M12 6A2 2 0 1 1 8 6A2 2 0 1 1 12 6M18 12A2 2 0 1 1 14 12A2 2 0 1 1 18 12M10 18A2 2 0 1 1 6 18A2 2 0 1 1 10 18",
  layout: "M2 4H22V20H2ZM8 4V15M16 4V20M2 15H16",
  focus: "M3 9V3H9M15 3H21V9M21 15V21H15M9 21H3V15M9 9H15V15H9Z",
  reload_css: "M8 6L2 12L8 18M16 6L22 12L16 18M14 4L10 20",
  color: "M12 2Q5 12 5 15A7 7 0 1 0 19 15Q19 12 12 2Z",
  search: "M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21",
};

export function Icon({ name }: { name: keyof typeof paths }) {
  return <svg aria-hidden="true" viewBox="0 0 24 24"><path d={paths[name]} /></svg>;
}

export function Logo() {
  return <strong className="brand">
    <svg aria-hidden="true" viewBox="0 0 30 32">
      <path fill="#65e0c8" d="M1 8L15 0L29 8L23 11.5L15 7L7 11.5V20.5L15 25V32L1 24Z"/>
      <path fill="#98b4ff" d="M29 10V24L17 31V24L23 20.5V13.5Z"/>
      <path fill="#bbf5ee" d="M10 13L15 10L20 13V19L15 22L10 19Z"/>
    </svg>L2 Next Editor
  </strong>;
}
