import React, { useMemo, useState } from 'react';
import type { BehaviourGraph, BehaviourNode } from '../engine/types';
import { Maximize2, Minus, Plus, Search } from 'lucide-react';

interface BehaviourMapProps {
  graph: BehaviourGraph;
  onInspectTrace: (traceId: string) => void;
  onNavigateContracts: () => void;
}

export function BehaviourMapView({
  graph,
  onInspectTrace,
  onNavigateContracts,
}: BehaviourMapProps) {
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [dragging, setDragging] = useState(false);
  const [dragOrigin, setDragOrigin] = useState({ x: 0, y: 0 });
  const [query, setQuery] = useState('');
  const [provenanceFilter, setProvenanceFilter] = useState<'all' | 'observed' | 'inferred'>('all');
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(
    graph.nodes[0]?.id ?? null,
  );

  const filteredNodes = useMemo(() => {
    const q = query.trim().toLowerCase();
    return graph.nodes.filter((n) => {
      const matchesQuery =
        !q ||
        n.label.toLowerCase().includes(q) ||
        n.kind.toLowerCase().includes(q) ||
        (n.service ?? '').toLowerCase().includes(q);
      const matchesProv =
        provenanceFilter === 'all' ||
        (provenanceFilter === 'observed' && n.evidenceClass === 'observed') ||
        (provenanceFilter === 'inferred' &&
          (n.evidenceClass === 'inferred' || n.evidenceClass === 'declared'));
      return matchesQuery && matchesProv;
    });
  }, [graph.nodes, query, provenanceFilter]);

  const visibleNodeIds = useMemo(
    () => new Set(filteredNodes.map((n) => n.id)),
    [filteredNodes],
  );

  const filteredEdges = useMemo(
    () =>
      graph.edges.filter(
        (e) =>
          visibleNodeIds.has(e.source) &&
          visibleNodeIds.has(e.target) &&
          (provenanceFilter === 'all' ||
            (provenanceFilter === 'observed' && e.evidenceClass === 'observed') ||
            (provenanceFilter === 'inferred' && e.evidenceClass !== 'observed')),
      ),
    [graph.edges, visibleNodeIds, provenanceFilter],
  );

  const selectedNode: BehaviourNode | undefined =
    graph.nodes.find((n) => n.id === selectedNodeId) ?? filteredNodes[0];

  const connectedEdges = selectedNode
    ? graph.edges.filter((e) => e.source === selectedNode.id || e.target === selectedNode.id)
    : [];

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-end justify-between gap-4 border-b border-slate-200 dark:border-slate-800 pb-5">
        <div>
          <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
            System Behaviour Map
          </h2>
          <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
            Interactive dependency and execution topology. Solid lines denote directly observed span calls; dashed lines denote declared or inferred contract links.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-3">
          <div className="relative">
            <Search
              className="w-4 h-4 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2"
              aria-hidden="true"
            />
            <label htmlFor="graph-search" className="sr-only">
              Search graph nodes
            </label>
            <input
              id="graph-search"
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Filter services or operations..."
              className="pl-9 pr-3 py-1.5 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-[#111827] text-slate-900 dark:text-slate-100 w-56"
            />
          </div>

          <div
            role="group"
            aria-label="Provenance filter"
            className="inline-flex items-center p-1 bg-slate-100 dark:bg-slate-800/80 rounded-lg"
          >
            {(['all', 'observed', 'inferred'] as const).map((mode) => (
              <button
                key={mode}
                type="button"
                onClick={() => setProvenanceFilter(mode)}
                className={`px-3 py-1 text-xs font-medium rounded-md transition-colors whitespace-nowrap shrink-0 ${
                  provenanceFilter === mode
                    ? 'bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100 shadow-xs'
                    : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-100'
                }`}
              >
                {mode === 'all' ? 'All Links' : mode === 'observed' ? 'Observed Only' : 'Declared / Inferred'}
              </button>
            ))}
          </div>
        </div>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-stretch">
        <div className="lg:col-span-8 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl overflow-hidden flex flex-col">
          <div className="flex items-center justify-between px-4 py-2.5 border-b border-slate-200 dark:border-slate-800 text-xs text-slate-500 dark:text-slate-400">
            <span className="font-mono tabular-nums">
              {filteredNodes.length} nodes · {filteredEdges.length} edges · Zoom {Math.round(zoom * 100)}%
            </span>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                aria-label="Zoom out graph"
                onClick={() => setZoom((z) => Math.max(0.6, Number((z - 0.15).toFixed(2))))}
                className="p-1.5 rounded-md border border-slate-200 dark:border-slate-700 hover:bg-slate-50 dark:hover:bg-slate-800 text-slate-700 dark:text-slate-300"
              >
                <Minus className="w-3.5 h-3.5" aria-hidden="true" />
              </button>
              <button
                type="button"
                aria-label="Zoom in graph"
                onClick={() => setZoom((z) => Math.min(1.8, Number((z + 0.15).toFixed(2))))}
                className="p-1.5 rounded-md border border-slate-200 dark:border-slate-700 hover:bg-slate-50 dark:hover:bg-slate-800 text-slate-700 dark:text-slate-300"
              >
                <Plus className="w-3.5 h-3.5" aria-hidden="true" />
              </button>
              <button
                type="button"
                aria-label="Reset graph viewport"
                onClick={() => {
                  setZoom(1);
                  setPan({ x: 0, y: 0 });
                }}
                className="p-1.5 rounded-md border border-slate-200 dark:border-slate-700 hover:bg-slate-50 dark:hover:bg-slate-800 text-slate-700 dark:text-slate-300"
              >
                <Maximize2 className="w-3.5 h-3.5" aria-hidden="true" />
              </button>
            </div>
          </div>

          <div
            data-testid="behaviour-graph-canvas"
            className="relative h-[470px] bg-slate-50/70 dark:bg-[#0B0F17] cursor-grab active:cursor-grabbing select-none overflow-hidden"
            onMouseDown={(e) => {
              setDragging(true);
              setDragOrigin({ x: e.clientX - pan.x, y: e.clientY - pan.y });
            }}
            onMouseMove={(e) => {
              if (!dragging) return;
              setPan({ x: e.clientX - dragOrigin.x, y: e.clientY - dragOrigin.y });
            }}
            onMouseUp={() => setDragging(false)}
            onMouseLeave={() => setDragging(false)}
          >
            <svg
              viewBox="0 0 1100 620"
              className="w-full h-full"
              role="img"
              aria-label="Interactive system behaviour dependency graph"
            >
              <defs>
                <marker
                  id="arrow-obs"
                  viewBox="0 0 10 10"
                  refX="9"
                  refY="5"
                  markerWidth="6"
                  markerHeight="6"
                  orient="auto-start-reverse"
                >
                  <path d="M 0 1 L 10 5 L 0 9 z" fill="#3B82F6" />
                </marker>
                <marker
                  id="arrow-inf"
                  viewBox="0 0 10 10"
                  refX="9"
                  refY="5"
                  markerWidth="6"
                  markerHeight="6"
                  orient="auto-start-reverse"
                >
                  <path d="M 0 1 L 10 5 L 0 9 z" fill="#D97706" />
                </marker>
              </defs>

              <g transform={`translate(${pan.x}, ${pan.y}) scale(${zoom})`}>
                {filteredEdges.map((edge) => {
                  const src = graph.nodes.find((n) => n.id === edge.source);
                  const dst = graph.nodes.find((n) => n.id === edge.target);
                  if (!src || !dst) return null;
                  const isObserved = edge.evidenceClass === 'observed';
                  const isHighlighted =
                    selectedNode && (edge.source === selectedNode.id || edge.target === selectedNode.id);

                  return (
                    <g key={edge.id}>
                      <line
                        x1={src.x}
                        y1={src.y}
                        x2={dst.x}
                        y2={dst.y}
                        stroke={isObserved ? (isHighlighted ? '#1D4ED8' : '#64748B') : '#D97706'}
                        strokeWidth={isHighlighted ? 2.4 : 1.5}
                        strokeDasharray={isObserved ? undefined : '6 4'}
                        markerEnd={isObserved ? 'url(#arrow-obs)' : 'url(#arrow-inf)'}
                        opacity={isHighlighted ? 1 : 0.72}
                      />
                      <text
                        x={(src.x + dst.x) / 2}
                        y={(src.y + dst.y) / 2 - 6}
                        textAnchor="middle"
                        fontSize="10"
                        className="fill-slate-500 dark:fill-slate-400 font-mono"
                      >
                        {edge.relation} ({edge.observationCount})
                      </text>
                    </g>
                  );
                })}

                {filteredNodes.map((node) => {
                  const isSelected = selectedNode?.id === node.id;
                  const fill =
                    node.kind === 'service'
                      ? '#1D4ED8'
                      : node.kind === 'contract'
                        ? '#D97706'
                        : '#0F172A';
                  return (
                    <g
                      key={node.id}
                      transform={`translate(${node.x}, ${node.y})`}
                      onClick={(e) => {
                        e.stopPropagation();
                        setSelectedNodeId(node.id);
                      }}
                      className="cursor-pointer"
                    >
                      <rect
                        x={-106}
                        y={-24}
                        width={212}
                        height={48}
                        rx={8}
                        fill={fill}
                        stroke={isSelected ? '#38BDF8' : '#334155'}
                        strokeWidth={isSelected ? 3 : 1}
                      />
                      <text
                        x={0}
                        y={-4}
                        textAnchor="middle"
                        fontSize="11"
                        fontWeight="600"
                        fill="#F8FAFC"
                      >
                        {node.label.length > 27 ? `${node.label.slice(0, 25)}...` : node.label}
                      </text>
                      <text
                        x={0}
                        y={12}
                        textAnchor="middle"
                        fontSize="10"
                        fill="#CBD5E1"
                        className="font-mono"
                      >
                        {node.kind} · {node.evidenceClass}
                      </text>
                    </g>
                  );
                })}
              </g>
            </svg>
          </div>
        </div>

        {/* Side Inspector Panel */}
        <aside className="lg:col-span-4 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-5 flex flex-col justify-between space-y-5">
          {selectedNode ? (
            <div className="space-y-5">
              <div>
                <div className="text-xs font-mono text-slate-500 dark:text-slate-400">
                  {selectedNode.kind} · Provenance: {selectedNode.evidenceClass}
                </div>
                <h3 className="mt-1 text-base font-semibold text-slate-900 dark:text-slate-100 break-words">
                  {selectedNode.label}
                </h3>
                {selectedNode.service && (
                  <p className="mt-1 text-xs text-slate-600 dark:text-slate-400">
                    Owning service: <span className="font-mono">{selectedNode.service}</span>
                  </p>
                )}
              </div>

              <div className="border-t border-slate-100 dark:border-slate-800 pt-4 space-y-2">
                <h4 className="text-xs font-semibold text-slate-700 dark:text-slate-300">
                  Connected Relationships ({connectedEdges.length})
                </h4>
                {connectedEdges.length === 0 ? (
                  <p className="text-xs text-slate-500 dark:text-slate-400">
                    No direct edges connected to this node.
                  </p>
                ) : (
                  <ul className="space-y-2 text-xs">
                    {connectedEdges.map((edge) => (
                      <li
                        key={edge.id}
                        className="py-1.5 border-b border-slate-100 dark:border-slate-800/70 last:border-0"
                      >
                        <div className="font-mono text-slate-800 dark:text-slate-200">
                          {edge.relation} · {edge.evidenceClass} ({edge.observationCount}x)
                        </div>
                        <div className="text-slate-500 dark:text-slate-400 truncate">
                          {edge.source.replace(/^(op|svc|contract):/, '')} →{' '}
                          {edge.target.replace(/^(op|svc|contract):/, '')}
                        </div>
                      </li>
                    ))}
                  </ul>
                )}
              </div>

              <div className="border-t border-slate-100 dark:border-slate-800 pt-4 space-y-2">
                <h4 className="text-xs font-semibold text-slate-700 dark:text-slate-300">
                  Supporting Trace Evidence
                </h4>
                {selectedNode.traceRefs.length === 0 ? (
                  <div className="space-y-2">
                    <p className="text-xs text-slate-500 dark:text-slate-400">
                      Declared contract node — no runtime verification traces linked yet.
                    </p>
                    <button
                      type="button"
                      onClick={onNavigateContracts}
                      className="text-xs font-medium text-blue-700 dark:text-blue-400 hover:underline"
                    >
                      Open Reality Contract Editor
                    </button>
                  </div>
                ) : (
                  <div className="flex flex-wrap gap-2">
                    {selectedNode.traceRefs.map((tid) => (
                      <button
                        key={tid}
                        type="button"
                        onClick={() => onInspectTrace(tid)}
                        className="text-xs font-mono text-blue-700 dark:text-blue-400 hover:underline"
                      >
                        {tid}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            </div>
          ) : (
            <p className="text-sm text-slate-500 dark:text-slate-400">
              Select a node on the behaviour map to inspect dependencies and trace provenance.
            </p>
          )}

          <div className="border-t border-slate-100 dark:border-slate-800 pt-3 text-xs text-slate-500 dark:text-slate-400">
            Drag canvas to pan · Click any service, operation, or contract node to inspect evidence.
          </div>
        </aside>
      </div>
    </div>
  );
}
