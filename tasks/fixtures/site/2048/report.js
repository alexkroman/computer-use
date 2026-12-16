// Not part of the game: reports the score and the highest tile seen to the benchmark's local server.
(function () {
  var best = 0;
  function report() {
    document.querySelectorAll(".tile-inner").forEach(function (tile) {
      best = Math.max(best, parseInt(tile.textContent, 10) || 0);
    });
    var score = parseInt(document.querySelector(".score-container").firstChild.textContent, 10) || 0;
    var over = document.querySelector(".game-message.game-over") ? 1 : 0;
    navigator.sendBeacon("/2048/report", new URLSearchParams({ best_tile: best, score: score, over: over }));
  }
  new MutationObserver(report).observe(document.querySelector(".tile-container"), { childList: true });
  report();
})();
