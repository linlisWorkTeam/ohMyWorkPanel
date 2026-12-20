export function ProductMark() {
  return <svg viewBox="0 0 36 36" width="34" height="34" aria-hidden="true">
    <path fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" strokeWidth="4"
      d="m4 9 7 19 7-15 7 15 5-12" />
    <circle fill="currentColor" cx="31" cy="8" r="3" />
  </svg>;
}

export function ProductName() {
  return <strong className="ui-product-name"><ProductMark />ohMyWorkPanel</strong>;
}
