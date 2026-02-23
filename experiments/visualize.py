#!/usr/bin/env python3
"""
Visualization script for Relevance Engine stress test results.
Reads experiments/results.json, generates charts in experiments/charts/.

Usage:
    pip install matplotlib
    python experiments/visualize.py
"""

import json
import os
import matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt
import matplotlib.ticker as ticker

RESULTS_PATH = os.path.join(os.path.dirname(__file__), "results.json")
CHARTS_DIR = os.path.join(os.path.dirname(__file__), "charts")

def load_results():
    with open(RESULTS_PATH) as f:
        return json.load(f)

def setup_style():
    plt.style.use('seaborn-v0_8-whitegrid')
    plt.rcParams.update({
        'font.family': 'sans-serif',
        'font.size': 11,
        'axes.titlesize': 14,
        'axes.titleweight': 'bold',
        'figure.facecolor': 'white',
        'axes.facecolor': '#fafafa',
        'grid.alpha': 0.3,
    })

def chart_bulk_insert(data):
    """Bar chart: Bulk insert time vs batch size"""
    fig, ax = plt.subplots(figsize=(10, 6))

    labels = [r['label'] for r in data]
    times = [r['duration_ms'] / 1000 for r in data]  # seconds
    ops = [r['ops_per_sec'] for r in data]

    bars = ax.bar(labels, times, color='#2d2d2d', width=0.6, edgecolor='white', linewidth=1.5)

    # Add ops/s labels on bars
    for bar, op in zip(bars, ops):
        ax.text(bar.get_x() + bar.get_width()/2, bar.get_height() + 0.1,
                f'{op:,.0f} ops/s', ha='center', va='bottom', fontsize=10, fontweight='bold')

    ax.set_xlabel('Batch Size')
    ax.set_ylabel('Time (seconds)')
    ax.set_title('Bulk Insert Performance')
    ax.set_ylim(0, max(times) * 1.3)

    plt.tight_layout()
    plt.savefig(os.path.join(CHARTS_DIR, 'bulk_insert.png'), dpi=150)
    plt.close()
    print("  ✅ bulk_insert.png")

def chart_query_latency(data):
    """Horizontal bar chart: Query response times"""
    fig, ax = plt.subplots(figsize=(12, 7))

    labels = [r['label'] for r in data]
    times = [r['duration_ms'] for r in data]

    colors = ['#1a1a1a' if t < 1 else '#4a4a4a' if t < 5 else '#8a8a8a' for t in times]
    bars = ax.barh(labels, times, color=colors, height=0.6, edgecolor='white', linewidth=1)

    for bar, t in zip(bars, times):
        ax.text(bar.get_width() + max(times) * 0.02, bar.get_y() + bar.get_height()/2,
                f'{t:.2f}ms', va='center', fontsize=10)

    ax.set_xlabel('Response Time (ms)')
    ax.set_title('Query Performance (avg over 10 iterations)')
    ax.invert_yaxis()
    ax.set_xlim(0, max(times) * 1.3)

    # Add threshold lines
    for threshold, label, color in [(1, '1ms', '#22c55e'), (5, '5ms', '#f59e0b'), (50, '50ms', '#ef4444')]:
        if max(times) > threshold * 0.5:
            ax.axvline(x=threshold, color=color, linestyle='--', alpha=0.5, linewidth=1)
            ax.text(threshold, -0.5, label, color=color, fontsize=8, ha='center')

    plt.tight_layout()
    plt.savefig(os.path.join(CHARTS_DIR, 'query_latency.png'), dpi=150)
    plt.close()
    print("  ✅ query_latency.png")

def chart_crawl_throughput(data):
    """Line chart: Crawl throughput vs concurrency"""
    fig, ax = plt.subplots(figsize=(10, 6))

    concurrency = [r['concurrency'] for r in data]
    throughput = [r['urls_per_sec'] for r in data]

    ax.plot(concurrency, throughput, 'o-', color='#1a1a1a', linewidth=2.5, markersize=8,
            markerfacecolor='white', markeredgecolor='#1a1a1a', markeredgewidth=2)

    for x, y in zip(concurrency, throughput):
        ax.annotate(f'{y:.1f}/s', (x, y), textcoords="offset points",
                    xytext=(0, 12), ha='center', fontsize=10, fontweight='bold')

    ax.set_xlabel('Concurrency Level')
    ax.set_ylabel('URLs/second')
    ax.set_title('Crawl Throughput vs Concurrency')
    ax.set_xticks(concurrency)
    ax.set_ylim(0, max(throughput) * 1.3)

    plt.tight_layout()
    plt.savefig(os.path.join(CHARTS_DIR, 'crawl_throughput.png'), dpi=150)
    plt.close()
    print("  ✅ crawl_throughput.png")

def chart_schema_distribution(data):
    """Pie chart: Schema type distribution based on filter results"""
    fig, axes = plt.subplots(1, 2, figsize=(14, 6))

    # Pie chart
    ax = axes[0]
    sizes = [data['filtered_count'], data['passed_count']]
    labels = [f"Filtered ({data['filtered_count']:,})", f"Passed ({data['passed_count']:,})"]
    colors = ['#d4d4d4', '#2d2d2d']
    explode = (0.05, 0)

    wedges, texts, autotexts = ax.pie(sizes, labels=labels, autopct='%1.1f%%',
                                       colors=colors, explode=explode,
                                       textprops={'fontsize': 11},
                                       wedgeprops={'edgecolor': 'white', 'linewidth': 2})
    autotexts[0].set_color('black')
    autotexts[1].set_color('white')
    ax.set_title('Schema Pre-Filtering Effectiveness')

    # Bar comparison
    ax = axes[1]
    categories = ['Before\nFiltering', 'After\nFiltering']
    values = [data['total_urls'], data['passed_count']]
    bars = ax.bar(categories, values, color=['#8a8a8a', '#2d2d2d'], width=0.5,
                  edgecolor='white', linewidth=2)

    for bar, v in zip(bars, values):
        ax.text(bar.get_x() + bar.get_width()/2, bar.get_height() + max(values)*0.02,
                f'{v:,}', ha='center', va='bottom', fontsize=12, fontweight='bold')

    reduction = data['total_urls'] - data['passed_count']
    ax.annotate(f'↓ {reduction:,} URLs saved\n({data["filter_rate_pct"]:.1f}% reduction)',
                xy=(0.5, (values[0] + values[1]) / 2),
                fontsize=11, ha='center', color='#666',
                bbox=dict(boxstyle='round,pad=0.5', facecolor='#f5f5f5', edgecolor='#ccc'))

    ax.set_ylabel('URL Count')
    ax.set_title('Schema Filtering: Before vs After')
    ax.yaxis.set_major_formatter(ticker.FuncFormatter(lambda x, p: f'{int(x):,}'))

    plt.tight_layout()
    plt.savefig(os.path.join(CHARTS_DIR, 'schema_filtering.png'), dpi=150)
    plt.close()
    print("  ✅ schema_filtering.png")

def chart_summary_table(results):
    """Summary metrics table"""
    fig, ax = plt.subplots(figsize=(12, 5))
    ax.axis('off')

    rows = []

    # Bulk insert
    for r in results['bulk_insert']:
        rows.append([r['label'], f"{r['duration_ms']:.0f}ms", f"{r['ops_per_sec']:,.0f}/s", "Insert"])

    # Queries
    for r in results['queries']:
        rows.append([r['label'], f"{r['duration_ms']:.2f}ms", f"{r['ops_per_sec']:,.0f}/s", "Query"])

    # Concurrent
    c = results['concurrent_api']
    rows.append([f"{c['concurrent_clients']} clients", f"{c['duration_ms']:.0f}ms",
                 f"{c['requests_per_sec']:,.0f}/s", "API Load"])

    # Crawl
    for r in results['crawl_throughput']:
        rows.append([f"Concurrency {r['concurrency']}", f"{r['duration_ms']:.0f}ms",
                     f"{r['urls_per_sec']:.1f}/s", "Crawl"])

    # Schema
    s = results['schema_filtering']
    rows.append([f"{s['total_urls']:,} URLs", f"{s['duration_ms']:.1f}ms",
                 f"{s['filter_rate_pct']:.1f}% filtered", "Schema Filter"])

    headers = ['Benchmark', 'Duration', 'Throughput', 'Category']
    table = ax.table(cellText=rows, colLabels=headers, loc='center', cellLoc='center')
    table.auto_set_font_size(False)
    table.set_fontsize(10)
    table.scale(1, 1.5)

    # Style header
    for j in range(len(headers)):
        table[(0, j)].set_facecolor('#2d2d2d')
        table[(0, j)].set_text_props(color='white', fontweight='bold')

    # Alternate row colors
    for i in range(1, len(rows) + 1):
        for j in range(len(headers)):
            table[(i, j)].set_facecolor('#f9f9f9' if i % 2 == 0 else 'white')

    ax.set_title('Performance Summary', fontsize=16, fontweight='bold', pad=20)

    plt.tight_layout()
    plt.savefig(os.path.join(CHARTS_DIR, 'summary_table.png'), dpi=150, bbox_inches='tight')
    plt.close()
    print("  ✅ summary_table.png")

def main():
    os.makedirs(CHARTS_DIR, exist_ok=True)
    setup_style()

    print("📊 Generating charts from stress test results...\n")

    results = load_results()

    chart_bulk_insert(results['bulk_insert'])
    chart_query_latency(results['queries'])
    chart_crawl_throughput(results['crawl_throughput'])
    chart_schema_distribution(results['schema_filtering'])
    chart_summary_table(results)

    print(f"\n✅ All charts saved to {CHARTS_DIR}/")

if __name__ == '__main__':
    main()
