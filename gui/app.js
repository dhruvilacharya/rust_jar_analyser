function internalToDisplay(name) {
  return name.replace(/\//g, ".");
}

function edgeColor(kind) {
  switch (kind) {
    case "invoke":
      return "#58a6ff";
    case "extends":
      return "#3fb950";
    case "implements":
      return "#d2a8ff";
    default:
      return "#8b949e";
  }
}

function buildGraph(data) {
  const cycleClasses = new Set(data.cycles.flat());
  const internal = new Set(data.classes);
  const external = new Set(data.external_classes);

  const nodeIds = new Set(data.classes);
  for (const edge of data.edges) {
    nodeIds.add(edge.from);
    nodeIds.add(edge.to);
  }

  const nodes = [...nodeIds].map((id) => ({
    data: {
      id,
      label: internalToDisplay(id),
      external: external.has(id) || !internal.has(id),
      inCycle: cycleClasses.has(id),
    },
  }));

  const edges = data.edges.map((edge, index) => {
    const inCycle =
      cycleClasses.has(edge.from) &&
      cycleClasses.has(edge.to) &&
      data.cycles.some(
        (cycle) => cycle.includes(edge.from) && cycle.includes(edge.to)
      );

    return {
      data: {
        id: `e${index}`,
        source: edge.from,
        target: edge.to,
        kind: edge.kind,
        inCycle,
        color: inCycle ? "#f85149" : edgeColor(edge.kind),
      },
    };
  });

  return { nodes, edges, cycleClasses };
}

function renderCycleList(cy, cycles) {
  const list = document.getElementById("cycle-list");
  list.innerHTML = "";

  if (cycles.length === 0) {
    list.innerHTML = '<p class="empty-state">No circular dependencies detected.</p>';
    return;
  }

  cycles.forEach((cycle, index) => {
    const item = document.createElement("li");
    const button = document.createElement("button");
    button.textContent = `${index + 1}. ${cycle.map(internalToDisplay).join(" → ")}`;
    button.addEventListener("click", () => {
      const collection = cy.collection();
      for (const className of cycle) {
        collection.merge(cy.getElementById(className));
      }
      cy.fit(collection, 60);
      cy.elements().removeClass("highlighted");
      collection.addClass("highlighted");
    });
    item.appendChild(button);
    list.appendChild(item);
  });
}

function showNodeDetails(cy, nodeId, data) {
  const details = document.getElementById("node-details");
  const inbound = data.edges
    .filter((edge) => edge.to === nodeId)
    .map((edge) => `${internalToDisplay(edge.from)} (${edge.kind})`);
  const outbound = data.edges
    .filter((edge) => edge.from === nodeId)
    .map((edge) => `${internalToDisplay(edge.to)} (${edge.kind})`);

  details.innerHTML = `
    <strong>${internalToDisplay(nodeId)}</strong>
    <p>${data.classes.includes(nodeId) ? "Internal class" : "External class"}</p>
    <p>Inbound (${inbound.length})</p>
    <ul class="dep-list">${inbound.map((item) => `<li>${item}</li>`).join("") || "<li>None</li>"}</ul>
    <p>Outbound (${outbound.length})</p>
    <ul class="dep-list">${outbound.map((item) => `<li>${item}</li>`).join("") || "<li>None</li>"}</ul>
  `;

  cy.elements().removeClass("highlighted");
  cy.getElementById(nodeId).addClass("highlighted");
}

async function init() {
  const response = await fetch("/api/graph");
  const data = await response.json();

  document.getElementById("source-label").textContent = `Analyzed: ${data.source}`;

  const graph = buildGraph(data);
  const cy = cytoscape({
    container: document.getElementById("cy"),
    elements: [...graph.nodes, ...graph.edges],
    style: [
      {
        selector: "node",
        style: {
          label: "data(label)",
          "text-valign": "center",
          "text-halign": "center",
          "font-size": "10px",
          color: "#e6edf3",
          "text-wrap": "wrap",
          "text-max-width": "120px",
          "background-color": "#1f6feb",
          width: "label",
          height: "label",
          padding: "10px",
          shape: "roundrectangle",
          "border-width": 2,
          "border-color": "#30363d",
        },
      },
      {
        selector: 'node[external = "true"]',
        style: {
          "background-color": "#21262d",
          "border-style": "dashed",
          "border-color": "#8b949e",
          color: "#9da7b3",
        },
      },
      {
        selector: 'node[inCycle = "true"]',
        style: {
          "background-color": "#da3633",
          "border-color": "#f85149",
          color: "#ffffff",
        },
      },
      {
        selector: "edge",
        style: {
          width: 2,
          "line-color": "data(color)",
          "target-arrow-color": "data(color)",
          "target-arrow-shape": "triangle",
          "curve-style": "bezier",
          opacity: 0.85,
        },
      },
      {
        selector: 'edge[inCycle = "true"]',
        style: {
          width: 4,
          opacity: 1,
        },
      },
      {
        selector: ".highlighted",
        style: {
          "overlay-opacity": 0.12,
          "overlay-color": "#58a6ff",
          "overlay-padding": "8px",
        },
      },
    ],
    layout: {
      name: "cose",
      animate: false,
      nodeRepulsion: 8000,
      idealEdgeLength: 100,
      padding: 30,
    },
  });

  renderCycleList(cy, data.cycles);

  cy.on("tap", "node", (event) => {
    showNodeDetails(cy, event.target.id(), data);
  });
}

init().catch((error) => {
  document.getElementById("source-label").textContent = `Failed to load graph: ${error}`;
});
