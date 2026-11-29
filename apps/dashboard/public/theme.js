// Applies the saved theme before first paint to avoid a flash. It is a separate
// file because the Content-Security-Policy forbids inline scripts.
;(function () {
  var theme = "light"
  try {
    if (localStorage.getItem("locmail.theme") === "dark") theme = "dark"
  } catch (error) {
    console.warn("Theme preference is unavailable", error)
  }
  document.documentElement.classList.add(theme)
})()
